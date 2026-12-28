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
import javax.net.ssl.SSLSocket

class MainActivity : AppCompatActivity() {

    private lateinit var ipText: TextView
    private lateinit var deviceText: TextView
    private lateinit var telemetryText: TextView
    private lateinit var pairUriInput: EditText
    private lateinit var clipboardInput: EditText
    private lateinit var linkStatusText: TextView
    private lateinit var receivedClipboardText: TextView
    private lateinit var disconnectLinkBtn: Button
    private lateinit var sendClipboardBtn: Button
    private lateinit var copyReceivedBtn: Button

    private lateinit var tabHome: LinearLayout
    private lateinit var tabLink: LinearLayout
    private lateinit var tabFiles: LinearLayout
    private lateinit var tabSecurity: LinearLayout

    private lateinit var navHomeBtn: Button
    private lateinit var navLinkBtn: Button
    private lateinit var navFilesBtn: Button
    private lateinit var navSecurityBtn: Button

    private var currentIp: String? = null
    private var lastReceivedClipboard: String? = null
    @Volatile private var activeSocket: SSLSocket? = null
    @Volatile private var activeOut: DataOutputStream? = null
    private val linkExecutor = Executors.newSingleThreadExecutor()
    private val sendExecutor = Executors.newSingleThreadExecutor()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        ipText = findViewById(R.id.ipText)
        deviceText = findViewById(R.id.deviceText)
        telemetryText = findViewById(R.id.telemetryText)
        pairUriInput = findViewById(R.id.pairUriInput)
        clipboardInput = findViewById(R.id.clipboardInput)
        linkStatusText = findViewById(R.id.linkStatusText)
        receivedClipboardText = findViewById(R.id.receivedClipboardText)
        disconnectLinkBtn = findViewById(R.id.disconnectLinkBtn)
        sendClipboardBtn = findViewById(R.id.sendClipboardBtn)
        copyReceivedBtn = findViewById(R.id.copyReceivedBtn)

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

        disconnectLinkBtn.setOnClickListener {
            closeActiveSession("Disconnected by user.")
        }

        sendClipboardBtn.setOnClickListener {
            val text = clipboardInput.text?.toString().orEmpty()
            sendClipboardOverLink(text)
        }

        copyReceivedBtn.setOnClickListener {
            val text = lastReceivedClipboard
            if (text.isNullOrEmpty()) {
                Toast.makeText(this, "No received text yet.", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            copyToClipboard("MIRRORA", text, "Copied received text")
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
        closeActiveSession("Companion closed.")
        linkExecutor.shutdownNow()
        sendExecutor.shutdownNow()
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

    private fun persistentDeviceId(): String {
        val prefs = getSharedPreferences("mirrora_link", Context.MODE_PRIVATE)
        val existing = prefs.getString("device_id", null)
        if (!existing.isNullOrBlank()) return existing
        val created = "android-${UUID.randomUUID()}"
        prefs.edit().putString("device_id", created).apply()
        return created
    }

    private fun handleDeepLink(intent: Intent?) {
        val data = intent?.data ?: return
        if (data.scheme == "mirrora" && data.host == "pair") {
            val raw = data.toString()
            selectTab("link")
            pairUriInput.setText(raw)
            // Require explicit user confirmation before opening a network connection.
            linkStatusText.text = try {
                val p = MirroraLinkClient.parsePairingUri(raw)
                val shortFp = p.expectedFingerprint.take(8).uppercase() + "..." + p.expectedFingerprint.takeLast(8).uppercase()
                "Ready to pair with ${p.name} (${p.host}:${p.port}, pin $shortFp). Tap 'Pair (Pinned TLS 1.3)' to confirm."
            } catch (e: Exception) {
                "Invalid pairing URI: ${e.message}"
            }
        }
    }

    private fun setSessionUiConnected(connected: Boolean) {
        disconnectLinkBtn.isEnabled = connected
        sendClipboardBtn.isEnabled = connected
    }

    private fun closeActiveSession(reason: String) {
        val out = activeOut
        val sock = activeSocket
        activeOut = null
        activeSocket = null
        if (out != null) {
            sendExecutor.execute {
                try {
                    MirroraLinkClient.writeFrame(out, MirroraLinkClient.disconnectFrame(reason))
                } catch (_: Exception) {
                }
                try {
                    sock?.close()
                } catch (_: Exception) {
                }
            }
        } else {
            try {
                sock?.close()
            } catch (_: Exception) {
            }
        }
        runOnUiThread {
            setSessionUiConnected(false)
            linkStatusText.text = reason
        }
    }

    private fun sendClipboardOverLink(text: String) {
        val out = activeOut
        if (out == null || activeSocket == null) {
            Toast.makeText(this, "Pair over TLS 1.3 Link first.", Toast.LENGTH_SHORT).show()
            return
        }
        val frame = try {
            MirroraLinkClient.clipboardFrame(text)
        } catch (e: Exception) {
            Toast.makeText(this, e.message ?: "Invalid clipboard text.", Toast.LENGTH_SHORT).show()
            return
        }
        sendExecutor.execute {
            val ok = try {
                MirroraLinkClient.writeFrame(out, frame)
                true
            } catch (e: Exception) {
                runOnUiThread { linkStatusText.text = "Send failed: ${e.message}" }
                false
            }
            if (ok) {
                runOnUiThread { Toast.makeText(this, "Sent over pinned TLS 1.3 Link", Toast.LENGTH_SHORT).show() }
            }
        }
    }

    private fun attemptLinkPairing(rawUri: String) {
        val payload = try {
            MirroraLinkClient.parsePairingUri(rawUri)
        } catch (e: Exception) {
            linkStatusText.text = "Invalid URI: ${e.message}"
            return
        }
        if (!MirroraLinkClient.isLocalLanAddress(payload.host)) {
            linkStatusText.text = "Blocked non-LAN address: ${payload.host}"
            return
        }
        closeActiveSession("Opening new TLS 1.3 session...")
        linkStatusText.text = "Connecting to ${payload.host}:${payload.port} with pinned TLS 1.3..."
        val deviceId = persistentDeviceId()
        val deviceName = "${Build.MANUFACTURER} ${Build.MODEL}".trim()
        linkExecutor.execute {
            try {
                val socket = MirroraLinkClient.connectPinnedTls13(
                    payload.host,
                    payload.port,
                    payload.expectedFingerprint,
                )
                socket.soTimeout = 0 // Keep session open for incoming frames.
                val out = DataOutputStream(socket.outputStream)
                val input = DataInputStream(socket.inputStream)
                MirroraLinkClient.writeFrame(out, MirroraLinkClient.pairRequestFrame(payload, deviceId, deviceName))
                val reply = MirroraLinkClient.readFrame(input)
                if (!reply.optBoolean("ok", false)) {
                    socket.close()
                    val err = reply.optString("error", "unknown error")
                    runOnUiThread {
                        setSessionUiConnected(false)
                        linkStatusText.text = "Server rejected pairing: $err"
                    }
                    return@execute
                }
                val hostName = reply.optString("name", payload.name)
                getSharedPreferences("mirrora_link", Context.MODE_PRIVATE).edit()
                    .putString("pinned_fp", payload.expectedFingerprint)
                    .putString("pinned_host", "${payload.host}:${payload.port}")
                    .putString("pinned_name", hostName)
                    .apply()

                activeSocket = socket
                activeOut = out
                runOnUiThread {
                    setSessionUiConnected(true)
                    linkStatusText.text = "Connected (pinned TLS 1.3) to $hostName. Sending & receiving enabled."
                }

                // Receive loop: handles ping/pong keepalives and incoming clipboard frames.
                while (activeSocket === socket && !socket.isClosed) {
                    val frame = MirroraLinkClient.readFrame(input)
                    when (frame.optString("type")) {
                        "ping" -> {
                            val nonce = frame.optLong("nonce", 0L)
                            sendExecutor.execute {
                                try {
                                    MirroraLinkClient.writeFrame(out, MirroraLinkClient.pongFrame(nonce))
                                } catch (_: Exception) {
                                }
                            }
                        }
                        "clipboard" -> {
                            val text = frame.optString("text", "")
                            if (text.isNotEmpty() && !text.contains('\u0000')) {
                                lastReceivedClipboard = text
                                runOnUiThread {
                                    receivedClipboardText.text = "Received (${text.length} chars): ${text.take(240)}"
                                    copyReceivedBtn.isEnabled = true
                                }
                                sendExecutor.execute {
                                    try {
                                        MirroraLinkClient.writeFrame(out, MirroraLinkClient.clipboardAckFrame(true))
                                    } catch (_: Exception) {
                                    }
                                }
                            } else {
                                sendExecutor.execute {
                                    try {
                                        MirroraLinkClient.writeFrame(out, MirroraLinkClient.clipboardAckFrame(false, "Invalid clipboard payload"))
                                    } catch (_: Exception) {
                                    }
                                }
                            }
                        }
                        "disconnect", "error" -> break
                    }
                }
                closeActiveSession("Session closed.")
            } catch (e: Exception) {
                runOnUiThread {
                    setSessionUiConnected(false)
                    linkStatusText.text = "TLS 1.3 Link failed: ${e.message}"
                }
            }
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
