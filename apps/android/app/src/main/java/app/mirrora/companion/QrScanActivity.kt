package app.mirrora.companion

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Offline in-app QR scanner powered by CameraX + ZXing (zero Play Services / ML Kit).
 * Requests CAMERA permission only when opened. Validates scanned URIs against
 * [LinkProtocol.parsePairingUri] before returning to MainActivity.
 */
class QrScanActivity : AppCompatActivity() {

    private lateinit var previewView: PreviewView
    private lateinit var statusText: TextView
    private lateinit var torchBtn: Button
    private lateinit var permissionCard: LinearLayout

    private val analysisExecutor = Executors.newSingleThreadExecutor()
    private val handled = AtomicBoolean(false)
    private var camera: Camera? = null
    private var torchEnabled = false
    private var lastRejectedAtMs = 0L

    private val reader = MultiFormatReader().apply {
        setHints(
            mapOf(
                DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                DecodeHintType.TRY_HARDER to true,
            ),
        )
    }

    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) {
            permissionCard.visibility = View.GONE
            startCamera()
        } else {
            permissionCard.visibility = View.VISIBLE
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        setContentView(R.layout.activity_qr_scan)
        applySystemBarInsets()

        previewView = findViewById(R.id.qrPreviewView)
        statusText = findViewById(R.id.qrStatusText)
        torchBtn = findViewById(R.id.qrTorchBtn)
        permissionCard = findViewById(R.id.qrPermissionCard)

        findViewById<Button>(R.id.qrCloseBtn).setOnClickListener {
            setResult(RESULT_CANCELED)
            finish()
        }
        torchBtn.setOnClickListener { toggleTorch() }
        val finishManual = View.OnClickListener {
            setResult(RESULT_CANCELED, Intent().putExtra(EXTRA_USE_MANUAL, true))
            finish()
        }
        findViewById<Button>(R.id.qrUseManualBtn).setOnClickListener(finishManual)
        findViewById<Button>(R.id.qrFallbackManualBtn).setOnClickListener(finishManual)
        findViewById<Button>(R.id.qrGrantCameraBtn).setOnClickListener {
            permissionLauncher.launch(Manifest.permission.CAMERA)
        }
        findViewById<Button>(R.id.qrOpenSettingsBtn).setOnClickListener {
            HyperOsHelper.openAppDetails(this)
        }

        if (hasCameraPermission()) {
            permissionCard.visibility = View.GONE
            startCamera()
        } else {
            permissionLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    override fun onResume() {
        super.onResume()
        if (hasCameraPermission() && permissionCard.visibility == View.VISIBLE) {
            permissionCard.visibility = View.GONE
            startCamera()
        }
    }

    override fun onDestroy() {
        analysisExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun hasCameraPermission(): Boolean {
        return ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) ==
            PackageManager.PERMISSION_GRANTED
    }

    private fun toggleTorch() {
        val cam = camera ?: return
        if (!cam.cameraInfo.hasFlashUnit()) {
            statusText.text = "Flash not available on this camera."
            return
        }
        torchEnabled = !torchEnabled
        cam.cameraControl.enableTorch(torchEnabled)
        torchBtn.text = if (torchEnabled) "Flash On" else "Flash"
    }

    private fun startCamera() {
        val providerFuture = ProcessCameraProvider.getInstance(this)
        providerFuture.addListener(
            {
                try {
                    val provider = providerFuture.get()
                    val preview = Preview.Builder().build().also {
                        it.surfaceProvider = previewView.surfaceProvider
                    }
                    val analysis = ImageAnalysis.Builder()
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .build()
                        .also { ia ->
                            ia.setAnalyzer(analysisExecutor) { image -> analyzeFrame(image) }
                        }
                    provider.unbindAll()
                    camera = provider.bindToLifecycle(
                        this,
                        CameraSelector.DEFAULT_BACK_CAMERA,
                        preview,
                        analysis,
                    )
                } catch (e: Exception) {
                    runOnUiThread {
                        statusText.text = "Could not start camera: ${e.message ?: "unavailable"}"
                    }
                }
            },
            ContextCompat.getMainExecutor(this),
        )
    }

    private fun analyzeFrame(image: ImageProxy) {
        if (handled.get()) {
            image.close()
            return
        }
        try {
            val plane = image.planes.firstOrNull() ?: return
            val buffer = plane.buffer
            val data = ByteArray(buffer.remaining())
            buffer.get(data)
            val width = image.width
            val height = image.height
            val rowStride = plane.rowStride

            val raw = decodeYuv(data, rowStride, width, height) ?: return
            val candidate = if (raw.contains("#mirrora://pair", ignoreCase = true)) {
                raw.substringAfter("#")
            } else {
                raw
            }
            if (raw.startsWith("WIFI:T:ADB;", ignoreCase = true)) {
                val now = System.currentTimeMillis()
                if (now - lastRejectedAtMs > 1800L) {
                    lastRejectedAtMs = now
                    runOnUiThread {
                        statusText.text = "That's the Wireless Debugging (ADB) QR code. Scan it in Android Settings → Developer options → Wireless debugging, or open the MIRRORA Link section on your PC for the Link QR."
                    }
                }
                return
            }
            try {
                LinkProtocol.parsePairingUri(candidate)
                if (handled.compareAndSet(false, true)) {
                    runOnUiThread {
                        setResult(RESULT_OK, Intent().putExtra(EXTRA_PAIR_URI, candidate))
                        finish()
                    }
                }
            } catch (e: Exception) {
                val now = System.currentTimeMillis()
                if (now - lastRejectedAtMs > 1800L) {
                    lastRejectedAtMs = now
                    runOnUiThread {
                        statusText.text = "Not a valid MIRRORA Link QR: ${e.message}"
                    }
                }
            }
        } catch (_: Exception) {
            // Skip malformed frame and continue scanning.
        } finally {
            image.close()
        }
    }

    private fun applySystemBarInsets() {
        val root = findViewById<View>(R.id.qrRoot)
        val topBar = findViewById<View>(R.id.qrTopBar)
        val bottomBar = findViewById<View>(R.id.qrBottomBar)

        val tLeft = topBar.paddingLeft
        val tTop = topBar.paddingTop
        val tRight = topBar.paddingRight
        val tBottom = topBar.paddingBottom

        val bLeft = bottomBar.paddingLeft
        val bTop = bottomBar.paddingTop
        val bRight = bottomBar.paddingRight
        val bBottom = bottomBar.paddingBottom

        ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
            )
            topBar.setPadding(tLeft + bars.left, tTop + bars.top, tRight + bars.right, tBottom)
            bottomBar.setPadding(bLeft + bars.left, bTop, bRight + bars.right, bBottom + bars.bottom)
            insets
        }
        ViewCompat.requestApplyInsets(root)
    }

    private fun decodeYuv(data: ByteArray, rowStride: Int, width: Int, height: Int): String? {
        val compact = if (rowStride == width) {
            data
        } else {
            val out = ByteArray(width * height)
            for (y in 0 until height) {
                val srcOffset = y * rowStride
                if (srcOffset + width <= data.size) {
                    System.arraycopy(data, srcOffset, out, y * width, width)
                }
            }
            out
        }
        val source = PlanarYUVLuminanceSource(compact, width, height, 0, 0, width, height, false)
        return try {
            reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
        } catch (_: NotFoundException) {
            // Try inverted (useful for dark-mode PC QR screens)
            try {
                reader.decodeWithState(BinaryBitmap(HybridBinarizer(source.invert()))).text
            } catch (_: NotFoundException) {
                null
            }
        } finally {
            reader.reset()
        }
    }

    companion object {
        const val EXTRA_PAIR_URI = "pair_uri"
        const val EXTRA_USE_MANUAL = "use_manual"
    }
}
