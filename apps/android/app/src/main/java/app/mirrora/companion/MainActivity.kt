package app.mirrora.companion

import android.app.DownloadManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.UUID
import java.util.concurrent.Executors

class MainActivity : AppCompatActivity() {

    private lateinit var ipText: TextView
    private lateinit var deviceText: TextView
    private lateinit var telemetryText: TextView
    private lateinit var pairUriInput: EditText
    private lateinit var clipboardInput: EditText
    private lateinit var linkStatusText: TextView

    private lateinit var tabHome: LinearLayout
    private lateinit var tabLink: LinearLayout
    private lateinit var tabFiles: LinearLayout
    private lateinit var tabSecurity: LinearLayout

    private lateinit var navHomeBtn: Button
    private lateinit var navLinkBtn: Button
    private lateinit var navFilesBtn: Button
    private lateinit var navSecurityBtn: Button

    private var currentIp: String? = null
    private val linkExecutor = Executors.newSingleThreadExecutor()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        ipText = findViewById(R.id.ipText)
        deviceText = findViewById(R.id.deviceText)
        telemetryText = findViewById(R.id.telemetryText)
        pairUriInput = findViewById(R.id.pairUriInput)
        clipboardInput = findViewById(R.id.clipboardInput)
        linkStatusText = findViewById(R.id.linkStatusText)

        tabHome = findViewById(R.id.tabHome)
        tabLink = findViewById(R.id.tabLink)
        tabFiles = findViewById(R.id.tabFiles)
        tabSecurity = findViewById(R.id.tabSecurity)

        navHomeBtn = findViewById(R.id.navHomeBtn)
        navLinkBtn = findViewById(R.id.navLinkBtn)
        navFilesBtn = findViewById(R.id.navFilesBtn)
        navSecurityBtn = findViewById(R.id.navSecurityBtn)

        navHomeBtn.setOnClickListener { selectTab("home") }
        navLinkBtn.setOnClickListener { selectTab("link") }
        navFilesBtn.setOnClickListener { selectTab("files") }
        navSecurityBtn.setOnClickListener { selectTab("security") }

        findViewById<Button>(R.id.copyIpBtn).setOnClickListener {
            val ip = currentIp
            if (ip == null) {
                Toast.makeText(this, "No local Wi-Fi IP detected.", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            copyToClipboard("MIRRORA IP", ip, "Copied $ip")
        }

        findViewById<Button>(R.id.refreshBtn).setOnClickListener { refreshStatus() }

        findViewById<Button>(R.id.devOptionsBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        }

        findViewById<Button>(R.id.aboutPhoneBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_DEVICE_INFO_SETTINGS)
        }

        findViewById<Button>(R.id.pairLinkBtn).setOnClickListener {
            attemptLinkPairing(pairUriInput.text?.toString().orEmpty())
        }

        findViewById<Button>(R.id.copySnippetBtn).setOnClickListener {
            val text = clipboardInput.text?.toString().orEmpty()
            if (text.isBlank()) {
                Toast.makeText(this, "Enter text first.", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            copyToClipboard("MIRRORA", text, "Copied to Android clipboard")
        }

        findViewById<Button>(R.id.openDownloadsBtn).setOnClickListener {
            try {
                startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
            } catch (_: Exception) {
                Toast.makeText(this, "No Downloads viewer found.", Toast.LENGTH_SHORT).show()
            }
        }

        findViewById<Button>(R.id.appInfoBtn).setOnClickListener {
            try {
                val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                    data = Uri.fromParts("package", packageName, null)
                }
                startActivity(intent)
            } catch (_: Exception) {
                openSettingsIntent(Settings.ACTION_SETTINGS)
            }
        }

        deviceText.text = "${Build.MANUFACTURER} ${Build.MODEL} · Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})"
        refreshStatus()
        handleDeepLink(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleDeepLink(intent)
    }

    override fun onResume() {
        super.onResume()
        refreshStatus()
    }

    override fun onDestroy() {
        linkExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun selectTab(tab: String) {
        tabHome.visibility = if (tab == "home") View.VISIBLE else View.GONE
        tabLink.visibility = if (tab == "link") View.VISIBLE else View.GONE
        tabFiles.visibility = if (tab == "files") View.VISIBLE else View.GONE
        tabSecurity.visibility = if (tab == "security") View.VISIBLE else View.GONE

        val activeBg = 0xFF23262F.toInt()
        val idleBg = 0xFF14161B.toInt()
        val activeFg = 0xFFECEEF2.toInt()
        val idleFg = 0xFF98A0AE.toInt()

        listOf(
            "home" to navHomeBtn,
            "link" to navLinkBtn,
            "files" to navFilesBtn,
            "security" to navSecurityBtn,
        ).forEach { (id, btn) ->
            val selected = id == tab
            btn.setBackgroundColor(if (selected) activeBg else idleBg)
            btn.setTextColor(if (selected) activeFg else idleFg)
        }
    }

    private fun handleDeepLink(intent: Intent?) {
        val data = intent?.data ?: return
        if (data.scheme == "mirrora" && data.host == "pair") {
            val raw = data.toString()
            selectTab("link")
            pairUriInput.setText(raw)
            attemptLinkPairing(raw)
        }
    }

    private fun attemptLinkPairing(rawUri: String) {
        val payload = try {
            MirroraLinkClient.parsePairingUri(rawUri)
        } catch (e: Exception) {
            linkStatusText.text = "Invalid URI: ${e.message}"
            return
        }
        linkStatusText.text = "Connecting to ${payload.host}:${payload.port} with pinned TLS 1.3..."
        val deviceId = "android-${UUID.randomUUID()}"
        val deviceName = "${Build.MANUFACTURER} ${Build.MODEL}".trim()
        linkExecutor.execute {
            val resultText = try {
                MirroraLinkClient.connectPinnedTls13(
                    payload.host,
                    payload.port,
                    payload.expectedFingerprint,
                ).use { socket ->
                    val out = DataOutputStream(socket.outputStream)
                    val input = DataInputStream(socket.inputStream)
                    MirroraLinkClient.writeFrame(out, MirroraLinkClient.pairRequestFrame(payload, deviceId, deviceName))
                    val reply = MirroraLinkClient.readFrame(input)
                    val ok = reply.optBoolean("ok", false)
                    if (ok) {
                        "Paired over pinned TLS 1.3 with ${reply.optString("name", payload.name)}."
                    } else {
                        "Server rejected pairing: ${reply.optString("error", "unknown error")}"
                    }
                }
            } catch (e: Exception) {
                "TLS 1.3 Link failed: ${e.message}"
            }
            runOnUiThread { linkStatusText.text = resultText }
        }
    }

    private fun refreshStatus() {
        currentIp = findLocalIpv4()
        ipText.text = currentIp ?: "Not on local Wi-Fi"
        val dm = resources.displayMetrics
        val battery = readBatteryLine()
        telemetryText.text = "${dm.widthPixels}x${dm.heightPixels} · $battery"
    }

    private fun readBatteryLine(): String {
        val bm = registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED)) ?: return "Battery N/A"
        val level = bm.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        val scale = bm.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1)
        val status = bm.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
        val tempTenths = bm.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1)
        val pct = if (level >= 0) "${(level * 100) / scale}%" else "N/A"
        val state = when (status) {
            BatteryManager.BATTERY_STATUS_CHARGING -> "charging"
            BatteryManager.BATTERY_STATUS_FULL -> "full"
            else -> "battery"
        }
        val temp = if (tempTenths > 0) " · ${tempTenths / 10}C" else ""
        return "$pct ($state)$temp"
    }

    private fun findLocalIpv4(): String? {
        return try {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return null
            for (iface in interfaces) {
                if (!iface.isUp || iface.isLoopback) continue
                for (addr in iface.inetAddresses) {
                    if (addr is Inet4Address && !addr.isLoopbackAddress && addr.isSiteLocalAddress) {
                        return addr.hostAddress
                    }
                }
            }
            null
        } catch (_: Exception) {
            null
        }
    }

    private fun copyToClipboard(label: String, text: String, toast: String) {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText(label, text))
        Toast.makeText(this, toast, Toast.LENGTH_SHORT).show()
    }

    private fun openSettingsIntent(action: String) {
        try {
            startActivity(Intent(action))
        } catch (_: Exception) {
            startActivity(Intent(Settings.ACTION_SETTINGS))
        }
    }
}
