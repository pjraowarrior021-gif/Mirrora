package app.mirrora.companion

import android.app.DownloadManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Typeface
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.StatFs
import android.provider.Settings
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import java.net.Inet4Address
import java.net.NetworkInterface
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors

class MainActivity : AppCompatActivity(), MirroraSessionManager.Listener {

    private lateinit var store: LocalStore
    private lateinit var identity: MirroraKeyStore.DeviceIdentityHandle
    private lateinit var localDeviceId: String
    private lateinit var sessionManager: MirroraSessionManager

    private val discoveryExecutor = Executors.newSingleThreadExecutor()
    private val unlockLockout = SecurityUtils.LockoutTracker()
    private val timeFmt = SimpleDateFormat("HH:mm:ss", Locale.US)

    // Header
    private lateinit var headerStatusPill: TextView
    private lateinit var headerLockBtn: Button
    private lateinit var mainScroll: ScrollView

    // Tabs
    private lateinit var tabHome: LinearLayout
    private lateinit var tabLink: LinearLayout
    private lateinit var tabShare: LinearLayout
    private lateinit var tabSecurity: LinearLayout

    private lateinit var navHomeBtn: Button
    private lateinit var navLinkBtn: Button
    private lateinit var navShareBtn: Button
    private lateinit var navSecurityBtn: Button

    // Home views
    private lateinit var homeRttText: TextView
    private lateinit var homeConnectionTitle: TextView
    private lateinit var homeConnectionDetail: TextView
    private lateinit var homeQuickConnectBtn: Button
    private lateinit var ipText: TextView
    private lateinit var deviceText: TextView
    private lateinit var telemetryText: TextView
    private lateinit var storageText: TextView

    // Link views
    private lateinit var activeSessionCard: LinearLayout
    private lateinit var sessionRttBadge: TextView
    private lateinit var sessionPeerName: TextView
    private lateinit var sessionPeerDetail: TextView
    private lateinit var pairUriInput: EditText
    private lateinit var linkStatusText: TextView
    private lateinit var discoverBtn: Button
    private lateinit var discoveryHintText: TextView
    private lateinit var discoveredPeersContainer: LinearLayout
    private lateinit var noPairedPeersText: TextView
    private lateinit var pairedPeersContainer: LinearLayout

    // Share views
    private lateinit var receivedBannerCard: LinearLayout
    private lateinit var receivedBannerMeta: TextView
    private lateinit var receivedBannerText: TextView
    private lateinit var clipboardSyncToggle: CheckBox
    private lateinit var clipboardAutoCopyToggle: CheckBox
    private lateinit var clipboardInput: EditText
    private lateinit var clipboardByteCount: TextView
    private lateinit var clipboardStatusText: TextView
    private lateinit var noClipboardHistoryText: TextView
    private lateinit var clipboardHistoryContainer: LinearLayout

    // Security views
    private lateinit var identityNameText: TextView
    private lateinit var identityFingerprintText: TextView
    private lateinit var pinStatusText: TextView
    private lateinit var autoReconnectToggle: CheckBox
    private lateinit var auditLogContainer: LinearLayout

    // Privacy lock overlay
    private lateinit var privacyLockOverlay: LinearLayout
    private lateinit var unlockPinInput: EditText
    private lateinit var unlockErrorText: TextView

    private var currentIp: String? = null
    private var lastReceivedText: String? = null
    private var currentTab: String = "home"

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        val storageKey = MirroraKeyStore.getOrCreateStorageKey()
        store = LocalStore(this, storageKey)
        identity = MirroraKeyStore.getOrCreateIdentity()
        localDeviceId = store.getOrCreateDeviceId()
        sessionManager = MirroraSessionManager(this)

        bindViews()
        wireActions()

        renderIdentity()
        renderToggles()
        refreshStatus()
        renderPairedPeers()
        renderClipboardHistory()
        renderAuditLog()
        renderSessionState()
        renderPrivacyLockOverlay()

        handleDeepLink(intent)

        // Opt-in auto-reconnect on launch if unlocked and a paired peer exists.
        if (!store.isPrivacyLocked && store.autoReconnectEnabled && !sessionManager.isConnected()) {
            store.getPairedPeers().firstOrNull()?.let { peer ->
                connectToPeer(peer)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleDeepLink(intent)
    }

    override fun onResume() {
        super.onResume()
        refreshStatus()
        renderPrivacyLockOverlay()
    }

    override fun onDestroy() {
        sessionManager.shutdown()
        discoveryExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun bindViews() {
        headerStatusPill = findViewById(R.id.headerStatusPill)
        headerLockBtn = findViewById(R.id.headerLockBtn)
        mainScroll = findViewById(R.id.mainScroll)

        tabHome = findViewById(R.id.tabHome)
        tabLink = findViewById(R.id.tabLink)
        tabShare = findViewById(R.id.tabShare)
        tabSecurity = findViewById(R.id.tabSecurity)

        navHomeBtn = findViewById(R.id.navHomeBtn)
        navLinkBtn = findViewById(R.id.navLinkBtn)
        navShareBtn = findViewById(R.id.navShareBtn)
        navSecurityBtn = findViewById(R.id.navSecurityBtn)

        homeRttText = findViewById(R.id.homeRttText)
        homeConnectionTitle = findViewById(R.id.homeConnectionTitle)
        homeConnectionDetail = findViewById(R.id.homeConnectionDetail)
        homeQuickConnectBtn = findViewById(R.id.homeQuickConnectBtn)
        ipText = findViewById(R.id.ipText)
        deviceText = findViewById(R.id.deviceText)
        telemetryText = findViewById(R.id.telemetryText)
        storageText = findViewById(R.id.storageText)

        activeSessionCard = findViewById(R.id.activeSessionCard)
        sessionRttBadge = findViewById(R.id.sessionRttBadge)
        sessionPeerName = findViewById(R.id.sessionPeerName)
        sessionPeerDetail = findViewById(R.id.sessionPeerDetail)
        pairUriInput = findViewById(R.id.pairUriInput)
        linkStatusText = findViewById(R.id.linkStatusText)
        discoverBtn = findViewById(R.id.discoverBtn)
        discoveryHintText = findViewById(R.id.discoveryHintText)
        discoveredPeersContainer = findViewById(R.id.discoveredPeersContainer)
        noPairedPeersText = findViewById(R.id.noPairedPeersText)
        pairedPeersContainer = findViewById(R.id.pairedPeersContainer)

        receivedBannerCard = findViewById(R.id.receivedBannerCard)
        receivedBannerMeta = findViewById(R.id.receivedBannerMeta)
        receivedBannerText = findViewById(R.id.receivedBannerText)
        clipboardSyncToggle = findViewById(R.id.clipboardSyncToggle)
        clipboardAutoCopyToggle = findViewById(R.id.clipboardAutoCopyToggle)
        clipboardInput = findViewById(R.id.clipboardInput)
        clipboardByteCount = findViewById(R.id.clipboardByteCount)
        clipboardStatusText = findViewById(R.id.clipboardStatusText)
        noClipboardHistoryText = findViewById(R.id.noClipboardHistoryText)
        clipboardHistoryContainer = findViewById(R.id.clipboardHistoryContainer)

        identityNameText = findViewById(R.id.identityNameText)
        identityFingerprintText = findViewById(R.id.identityFingerprintText)
        pinStatusText = findViewById(R.id.pinStatusText)
        autoReconnectToggle = findViewById(R.id.autoReconnectToggle)
        auditLogContainer = findViewById(R.id.auditLogContainer)

        privacyLockOverlay = findViewById(R.id.privacyLockOverlay)
        unlockPinInput = findViewById(R.id.unlockPinInput)
        unlockErrorText = findViewById(R.id.unlockErrorText)
    }

    private fun wireActions() {
        // Bottom nav
        navHomeBtn.setOnClickListener { selectTab("home") }
        navLinkBtn.setOnClickListener { selectTab("link") }
        navShareBtn.setOnClickListener { selectTab("share") }
        navSecurityBtn.setOnClickListener { selectTab("security") }

        // Header lock
        headerLockBtn.setOnClickListener { lockApp() }

        // Home tab
        homeQuickConnectBtn.setOnClickListener {
            if (sessionManager.isConnected()) {
                selectTab("link")
            } else {
                val last = store.getPairedPeers().firstOrNull()
                if (last != null) {
                    selectTab("link")
                    connectToPeer(last)
                } else {
                    selectTab("link")
                }
            }
        }
        findViewById<Button>(R.id.homeOpenShareBtn).setOnClickListener { selectTab("share") }
        findViewById<Button>(R.id.copyIpBtn).setOnClickListener {
            val ip = currentIp
            if (ip == null) {
                toast("No local Wi-Fi IP detected.")
            } else {
                copyToClipboard("MIRRORA IP", ip, "Copied $ip")
            }
        }
        findViewById<Button>(R.id.refreshBtn).setOnClickListener {
            refreshStatus()
            toast("Status refreshed")
        }
        findViewById<Button>(R.id.devOptionsBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        }
        findViewById<Button>(R.id.aboutPhoneBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_DEVICE_INFO_SETTINGS)
        }

        // Link tab
        findViewById<Button>(R.id.pingSessionBtn).setOnClickListener {
            if (sessionManager.isConnected()) {
                sessionManager.sendPing()
                toast("Ping sent")
            }
        }
        findViewById<Button>(R.id.disconnectSessionBtn).setOnClickListener {
            sessionManager.disconnect("Closed by user on Android.")
            store.logAudit("link", "info", "Session closed", "Disconnected from PC manually.")
            renderAuditLog()
        }
        findViewById<Button>(R.id.pairLinkBtn).setOnClickListener {
            attemptUriPairing(pairUriInput.text?.toString().orEmpty())
        }
        findViewById<Button>(R.id.pasteUriBtn).setOnClickListener {
            val text = readFromClipboard()
            if (text.isNullOrBlank()) {
                toast("Clipboard is empty.")
            } else {
                pairUriInput.setText(text.trim())
            }
        }
        findViewById<Button>(R.id.manualPairBtn).setOnClickListener {
            showManualPairDialog(null)
        }
        discoverBtn.setOnClickListener { runLanDiscovery() }

        // Share tab
        clipboardSyncToggle.setOnCheckedChangeListener { _, checked ->
            store.clipboardSyncEnabled = checked
            store.logAudit("clipboard", "info", if (checked) "Clipboard sync enabled" else "Clipboard sync disabled", "Global opt-in toggle changed.")
            renderAuditLog()
        }
        clipboardAutoCopyToggle.setOnCheckedChangeListener { _, checked ->
            store.clipboardAutoCopy = checked
        }
        clipboardInput.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                val bytes = s?.toString()?.toByteArray(Charsets.UTF_8)?.size ?: 0
                clipboardByteCount.text = "$bytes / ${LinkProtocol.MAX_CLIPBOARD_BYTES} bytes"
                val color = if (bytes > LinkProtocol.MAX_CLIPBOARD_BYTES) R.color.danger else R.color.fg_subtle
                clipboardByteCount.setTextColor(ContextCompat.getColor(this@MainActivity, color))
            }
        })
        findViewById<Button>(R.id.copyReceivedBtn).setOnClickListener {
            val txt = lastReceivedText
            if (!txt.isNullOrEmpty()) {
                copyToClipboard("MIRRORA", txt, "Copied received text")
            }
        }
        findViewById<Button>(R.id.sendClipboardBtn).setOnClickListener { sendClipboardText() }
        findViewById<Button>(R.id.pasteFromPhoneBtn).setOnClickListener {
            val text = readFromClipboard()
            if (text.isNullOrBlank()) {
                toast("Android clipboard is empty.")
            } else {
                clipboardInput.setText(text)
            }
        }
        findViewById<Button>(R.id.copySnippetBtn).setOnClickListener {
            val text = clipboardInput.text?.toString().orEmpty()
            try {
                LinkProtocol.validateClipboardText(text)
                copyToClipboard("MIRRORA", text, "Copied to Android clipboard")
                store.addClipboardItem(text, "local", "This phone")
                renderClipboardHistory()
            } catch (e: Exception) {
                toast(e.message ?: "Invalid clipboard text.")
            }
        }
        findViewById<Button>(R.id.clearClipboardBtn).setOnClickListener {
            AlertDialog.Builder(this)
                .setTitle("Clear clipboard history?")
                .setMessage("All encrypted clipboard entries stored on this phone will be deleted.")
                .setPositiveButton("Clear") { _, _ ->
                    store.clearClipboardHistory()
                    lastReceivedText = null
                    receivedBannerCard.visibility = View.GONE
                    store.logAudit("clipboard", "info", "Clipboard history cleared", "Deleted all stored entries.")
                    renderClipboardHistory()
                    renderAuditLog()
                }
                .setNegativeButton("Cancel", null)
                .show()
        }
        findViewById<Button>(R.id.openDownloadsBtn).setOnClickListener {
            try {
                startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
            } catch (_: Exception) {
                toast("No Downloads viewer found.")
            }
        }

        // Security tab
        findViewById<Button>(R.id.copyFingerprintBtn).setOnClickListener {
            copyToClipboard(
                "MIRRORA Fingerprint",
                LinkProtocol.formatFingerprint(identity.fingerprintHex),
                "Copied SHA-256 fingerprint",
            )
        }
        findViewById<Button>(R.id.editDeviceNameBtn).setOnClickListener { showRenameDeviceDialog() }
        findViewById<Button>(R.id.rotateIdentityBtn).setOnClickListener { showRotateIdentityDialog() }
        findViewById<Button>(R.id.setPinBtn).setOnClickListener { showSetPinDialog() }
        findViewById<Button>(R.id.lockNowBtn).setOnClickListener { lockApp() }
        autoReconnectToggle.setOnCheckedChangeListener { _, checked ->
            store.autoReconnectEnabled = checked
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
        findViewById<Button>(R.id.clearAuditBtn).setOnClickListener {
            store.clearAuditLog()
            renderAuditLog()
            toast("Audit log cleared")
        }

        // Privacy lock overlay
        findViewById<Button>(R.id.unlockBtn).setOnClickListener { attemptUnlock() }
    }

    private fun selectTab(tab: String) {
        currentTab = tab
        tabHome.visibility = if (tab == "home") View.VISIBLE else View.GONE
        tabLink.visibility = if (tab == "link") View.VISIBLE else View.GONE
        tabShare.visibility = if (tab == "share") View.VISIBLE else View.GONE
        tabSecurity.visibility = if (tab == "security") View.VISIBLE else View.GONE
        mainScroll.scrollTo(0, 0)

        val navs = listOf(
            "home" to navHomeBtn,
            "link" to navLinkBtn,
            "share" to navShareBtn,
            "security" to navSecurityBtn,
        )
        for ((id, btn) in navs) {
            val active = id == tab
            btn.setBackgroundResource(if (active) R.drawable.bg_btn_secondary else android.R.color.transparent)
            btn.setTextColor(ContextCompat.getColor(this, if (active) R.color.fg else R.color.fg_muted))
            btn.typeface = if (active) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
        }
    }

    private fun handleDeepLink(intent: Intent?) {
        val data = intent?.data ?: return
        if (data.scheme == "mirrora" && data.host == "pair") {
            if (store.isPrivacyLocked) {
                toast("Unlock MIRRORA before pairing.")
                return
            }
            val raw = data.toString()
            selectTab("link")
            pairUriInput.setText(raw)
            attemptUriPairing(raw)
        }
    }

    private fun attemptUriPairing(rawUri: String) {
        val payload = try {
            LinkProtocol.parsePairingUri(rawUri)
        } catch (e: Exception) {
            linkStatusText.text = "Invalid URI: ${e.message}"
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.danger))
            return
        }
        if (!LinkProtocol.isLocalHostOrIpLiteral(payload.host)) {
            linkStatusText.text = "Blocked non-local host: MIRRORA Link only pairs on local Wi-Fi."
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.danger))
            store.logAudit("security", "warning", "Non-LAN pairing blocked", "Refused host ${payload.host}")
            renderAuditLog()
            return
        }
        linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.fg_muted))
        sessionManager.pairAndConnect(
            host = payload.host,
            port = payload.port,
            code = payload.code,
            token = payload.token,
            expectedServerFingerprint = payload.expectedFingerprint,
            expectedServerDeviceId = payload.deviceId,
            localDeviceId = localDeviceId,
            localDeviceName = store.getDeviceName(),
            localFingerprintHex = identity.fingerprintHex,
            keyManagers = identity.keyManagers,
        )
    }

    private fun showManualPairDialog(prefill: LinkProtocol.DiscoveredPeer?) {
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 24, 48, 8)
        }
        val hostInput = EditText(this).apply {
            hint = "PC IP (e.g. 192.168.1.42)"
            setText(prefill?.address.orEmpty())
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            setTextColor(ContextCompat.getColor(context, R.color.fg))
            setHintTextColor(ContextCompat.getColor(context, R.color.fg_subtle))
        }
        val portInput = EditText(this).apply {
            hint = "Port (default 45823)"
            setText((prefill?.port ?: LinkProtocol.LINK_PORT).toString())
            inputType = InputType.TYPE_CLASS_NUMBER
            setTextColor(ContextCompat.getColor(context, R.color.fg))
            setHintTextColor(ContextCompat.getColor(context, R.color.fg_subtle))
        }
        val codeInput = EditText(this).apply {
            hint = "6-digit pairing code"
            inputType = InputType.TYPE_CLASS_NUMBER
            setTextColor(ContextCompat.getColor(context, R.color.fg))
            setHintTextColor(ContextCompat.getColor(context, R.color.fg_subtle))
        }
        val fpInput = EditText(this).apply {
            hint = "Expected SHA-256 fingerprint (optional)"
            setText(prefill?.fingerprint.orEmpty())
            inputType = InputType.TYPE_CLASS_TEXT
            setTextColor(ContextCompat.getColor(context, R.color.fg))
            setHintTextColor(ContextCompat.getColor(context, R.color.fg_subtle))
        }
        container.addView(hostInput)
        container.addView(portInput)
        container.addView(codeInput)
        container.addView(fpInput)

        AlertDialog.Builder(this)
            .setTitle(prefill?.let { "Pair with ${it.name}" } ?: "Manual 6-digit pairing")
            .setView(container)
            .setPositiveButton("Pair") { _, _ ->
                val host = hostInput.text.toString().trim()
                val port = portInput.text.toString().toIntOrNull() ?: LinkProtocol.LINK_PORT
                val code = codeInput.text.toString().trim()
                val fpRaw = fpInput.text.toString().trim()
                if (code.length != 6 || !code.all { it in '0'..'9' }) {
                    toast("Pairing code must be exactly 6 digits.")
                    return@setPositiveButton
                }
                val expectedFp = if (fpRaw.isEmpty()) {
                    null
                } else {
                    LinkProtocol.normalizeFingerprint(fpRaw) ?: run {
                        toast("Fingerprint must be 64 hex characters.")
                        return@setPositiveButton
                    }
                }
                linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.fg_muted))
                sessionManager.pairAndConnect(
                    host = host,
                    port = port,
                    code = code,
                    token = null,
                    expectedServerFingerprint = expectedFp,
                    expectedServerDeviceId = prefill?.deviceId,
                    localDeviceId = localDeviceId,
                    localDeviceName = store.getDeviceName(),
                    localFingerprintHex = identity.fingerprintHex,
                    keyManagers = identity.keyManagers,
                )
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun connectToPeer(peer: LocalStore.PairedPeer) {
        if (store.isPrivacyLocked) {
            toast("Unlock MIRRORA first.")
            return
        }
        linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.fg_muted))
        sessionManager.connectPinned(
            peer = peer,
            localDeviceId = localDeviceId,
            localDeviceName = store.getDeviceName(),
            localFingerprintHex = identity.fingerprintHex,
            keyManagers = identity.keyManagers,
        )
    }

    private fun runLanDiscovery() {
        discoverBtn.isEnabled = false
        discoverBtn.text = "Scanning…"
        discoveryHintText.text = "Sending UDP broadcast on local Wi-Fi (port ${LinkProtocol.DISCOVERY_PORT})…"
        discoveredPeersContainer.removeAllViews()

        discoveryExecutor.execute {
            val peers = try {
                MirroraLinkClient.discoverPeers(excludeDeviceId = localDeviceId)
            } catch (e: Exception) {
                runOnUiThread {
                    discoverBtn.isEnabled = true
                    discoverBtn.text = "Scan Wi-Fi"
                    discoveryHintText.text = "Discovery failed: ${e.message}"
                }
                return@execute
            }
            runOnUiThread {
                discoverBtn.isEnabled = true
                discoverBtn.text = "Scan Wi-Fi"
                if (peers.isEmpty()) {
                    discoveryHintText.text = "No PCs answered. Ensure Link listener is started on Desktop and both devices share the same Wi-Fi."
                    return@runOnUiThread
                }
                discoveryHintText.text = "Found ${peers.size} PC(s). Tap one to pair with its 6-digit code:"
                for (peer in peers) {
                    val row = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                        setBackgroundResource(R.drawable.bg_item)
                        setPadding(32, 24, 32, 24)
                        layoutParams = LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { bottomMargin = 16 }
                        setOnClickListener { showManualPairDialog(peer) }
                    }
                    row.addView(
                        TextView(this).apply {
                            text = "${peer.name}  ·  ${peer.platform}"
                            setTextColor(ContextCompat.getColor(context, R.color.fg))
                            textSize = 14f
                            typeface = Typeface.DEFAULT_BOLD
                        },
                    )
                    row.addView(
                        TextView(this).apply {
                            text = "${peer.address}:${peer.port}  ·  ${LinkProtocol.shortFingerprint(peer.fingerprint)}"
                            setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                            textSize = 11.5f
                            typeface = Typeface.MONOSPACE
                        },
                    )
                    discoveredPeersContainer.addView(row)
                }
            }
        }
    }

    private fun sendClipboardText() {
        if (store.isPrivacyLocked) {
            toast("Unlock MIRRORA first.")
            return
        }
        val session = sessionManager.currentSession
        if (session == null || !sessionManager.isConnected()) {
            clipboardStatusText.text = "Connect to a paired PC in the Link tab first."
            clipboardStatusText.setTextColor(ContextCompat.getColor(this, R.color.warning))
            return
        }
        if (!store.clipboardSyncEnabled) {
            clipboardStatusText.text = "Enable clipboard exchange above first (opt-in)."
            clipboardStatusText.setTextColor(ContextCompat.getColor(this, R.color.warning))
            return
        }
        val text = clipboardInput.text?.toString().orEmpty()
        try {
            LinkProtocol.validateClipboardText(text)
            val sent = sessionManager.sendClipboard(text)
            if (sent) {
                clipboardStatusText.text = "Sending ${text.toByteArray(Charsets.UTF_8).size} bytes to ${session.peerName}…"
                clipboardStatusText.setTextColor(ContextCompat.getColor(this, R.color.fg_muted))
                store.addClipboardItem(text, "sent", session.peerName)
                store.logAudit("clipboard", "info", "Clipboard sent", "Sent ${text.toByteArray(Charsets.UTF_8).size} bytes to ${session.peerName}.")
                renderClipboardHistory()
                renderAuditLog()
            } else {
                clipboardStatusText.text = "Session closed before sending."
                clipboardStatusText.setTextColor(ContextCompat.getColor(this, R.color.danger))
            }
        } catch (e: Exception) {
            clipboardStatusText.text = e.message
            clipboardStatusText.setTextColor(ContextCompat.getColor(this, R.color.danger))
        }
    }

    private fun lockApp() {
        sessionManager.disconnect("Emergency Privacy Lock activated.")
        store.isPrivacyLocked = true
        store.logAudit("security", "warning", "Privacy Lock activated", "Stopped Link sessions and locked app.")
        renderAuditLog()
        renderSessionState()
        renderPrivacyLockOverlay()
    }

    private fun attemptUnlock() {
        val now = System.currentTimeMillis()
        if (unlockLockout.isLockedOut(now)) {
            unlockErrorText.text = "Too many attempts. Try again in ${unlockLockout.remainingSeconds(now)}s."
            return
        }
        val pinHash = store.getPinHash()
        if (pinHash == null) {
            store.isPrivacyLocked = false
            unlockErrorText.text = ""
            renderPrivacyLockOverlay()
            return
        }
        val entered = unlockPinInput.text?.toString().orEmpty()
        if (SecurityUtils.verifyPin(entered, pinHash)) {
            unlockLockout.recordSuccess()
            store.isPrivacyLocked = false
            unlockPinInput.setText("")
            unlockErrorText.text = ""
            store.logAudit("security", "info", "Privacy Lock released", "Unlocked successfully.")
            renderAuditLog()
            renderPrivacyLockOverlay()
        } else {
            val lockedOut = unlockLockout.recordFailure(now)
            unlockErrorText.text = if (lockedOut) {
                "Locked out for 60 seconds after ${SecurityUtils.MAX_UNLOCK_FAILURES} failed attempts."
            } else {
                "Incorrect PIN. ${SecurityUtils.MAX_UNLOCK_FAILURES - unlockLockout.failedAttempts} attempt(s) remaining."
            }
            store.logAudit("security", "warning", "Unlock failed", "Incorrect Privacy Lock PIN entered.")
            renderAuditLog()
        }
    }

    private fun showSetPinDialog() {
        val input = EditText(this).apply {
            hint = "4–64 chars (leave blank to remove PIN)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setTextColor(ContextCompat.getColor(context, R.color.fg))
            setHintTextColor(ContextCompat.getColor(context, R.color.fg_subtle))
        }
        val wrap = LinearLayout(this).apply {
            setPadding(48, 24, 48, 8)
            addView(input, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        AlertDialog.Builder(this)
            .setTitle("Privacy Lock PIN / passphrase")
            .setView(wrap)
            .setPositiveButton("Save") { _, _ ->
                val raw = input.text?.toString().orEmpty().trim()
                if (raw.isEmpty()) {
                    store.clearPin()
                    store.logAudit("security", "warning", "Privacy PIN removed", "Privacy Lock now unlocks without a PIN.")
                    toast("PIN removed")
                } else {
                    try {
                        store.setPin(raw)
                        store.logAudit("security", "info", "Privacy PIN updated", "Stored using PBKDF2-HMAC-SHA256.")
                        toast("Privacy Lock PIN saved")
                    } catch (e: Exception) {
                        toast(e.message ?: "Invalid PIN")
                    }
                }
                renderIdentity()
                renderAuditLog()
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun showRenameDeviceDialog() {
        val input = EditText(this).apply {
            setText(store.getDeviceName())
            inputType = InputType.TYPE_CLASS_TEXT
            setTextColor(ContextCompat.getColor(context, R.color.fg))
        }
        val wrap = LinearLayout(this).apply {
            setPadding(48, 24, 48, 8)
            addView(input, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        AlertDialog.Builder(this)
            .setTitle("Rename this device")
            .setView(wrap)
            .setPositiveButton("Save") { _, _ ->
                try {
                    store.setDeviceName(input.text?.toString().orEmpty())
                    renderIdentity()
                    toast("Device name updated")
                } catch (e: Exception) {
                    toast(e.message ?: "Invalid name")
                }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun showRotateIdentityDialog() {
        AlertDialog.Builder(this)
            .setTitle("Rotate device identity?")
            .setMessage("This generates a new ECDSA P-256 certificate in Android Keystore. Previously paired PCs will need to re-pair with this phone.")
            .setPositiveButton("Rotate") { _, _ ->
                sessionManager.disconnect("Device identity rotated.")
                identity = MirroraKeyStore.rotateIdentity()
                store.logAudit("security", "warning", "Identity rotated", "New cert ${LinkProtocol.shortFingerprint(identity.fingerprintHex)}")
                renderIdentity()
                renderAuditLog()
                toast("Identity rotated. Re-pair PCs to connect.")
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    // ---- Rendering helpers ----

    private fun renderIdentity() {
        identityNameText.text = "${store.getDeviceName()} · $localDeviceId"
        identityFingerprintText.text = LinkProtocol.formatFingerprint(identity.fingerprintHex)
        pinStatusText.text = if (store.hasPin()) {
            "Privacy Lock PIN: Protected (PBKDF2-HMAC-SHA256)"
        } else {
            "Privacy Lock PIN: Not set"
        }
    }

    private fun renderToggles() {
        clipboardSyncToggle.isChecked = store.clipboardSyncEnabled
        clipboardAutoCopyToggle.isChecked = store.clipboardAutoCopy
        autoReconnectToggle.isChecked = store.autoReconnectEnabled
    }

    private fun renderPrivacyLockOverlay() {
        val locked = store.isPrivacyLocked
        privacyLockOverlay.visibility = if (locked) View.VISIBLE else View.GONE
        unlockPinInput.visibility = if (store.hasPin()) View.VISIBLE else View.GONE
    }

    private fun renderSessionState() {
        val s = sessionManager.currentSession
        if (s != null && sessionManager.isConnected()) {
            val rttStr = s.lastRttMs?.let { "${it} ms" } ?: "TLS 1.3"
            headerStatusPill.text = "Connected"
            headerStatusPill.setTextColor(ContextCompat.getColor(this, R.color.success))
            homeRttText.text = rttStr
            homeConnectionTitle.text = s.peerName
            homeConnectionDetail.text = "${s.host}:${s.port} · Pinned ${LinkProtocol.shortFingerprint(s.peerFingerprint)}"
            homeQuickConnectBtn.text = "View Session"

            activeSessionCard.visibility = View.VISIBLE
            sessionRttBadge.text = s.lastRttMs?.let { "$it ms" } ?: "— ms"
            sessionPeerName.text = s.peerName
            sessionPeerDetail.text = "${s.host}:${s.port} · ${s.peerPlatform}\n${LinkProtocol.shortFingerprint(s.peerFingerprint)}"
        } else {
            headerStatusPill.text = if (store.isPrivacyLocked) "Locked" else "Offline"
            headerStatusPill.setTextColor(ContextCompat.getColor(this, if (store.isPrivacyLocked) R.color.danger else R.color.fg_muted))
            homeRttText.text = "TLS 1.3"
            homeConnectionTitle.text = "Not connected to a PC"
            val hasPeers = store.getPairedPeers().isNotEmpty()
            homeConnectionDetail.text = if (hasPeers) {
                "Tap Reconnect below or open Link to connect to your paired PC."
            } else {
                "Open the Link tab to discover your PC on Wi-Fi or scan its pairing QR code."
            }
            homeQuickConnectBtn.text = if (hasPeers) "Reconnect PC" else "Connect PC"
            activeSessionCard.visibility = View.GONE
        }
    }

    private fun renderPairedPeers() {
        val peers = store.getPairedPeers()
        pairedPeersContainer.removeAllViews()
        noPairedPeersText.visibility = if (peers.isEmpty()) View.VISIBLE else View.GONE

        for (peer in peers) {
            val card = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundResource(R.drawable.bg_item)
                setPadding(32, 24, 32, 24)
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { bottomMargin = 16 }
            }
            card.addView(
                TextView(this).apply {
                    text = "${peer.name}  ·  ${peer.platform}"
                    setTextColor(ContextCompat.getColor(context, R.color.fg))
                    textSize = 14f
                    typeface = Typeface.DEFAULT_BOLD
                },
            )
            card.addView(
                TextView(this).apply {
                    text = "${peer.host}:${peer.port} · ${LinkProtocol.shortFingerprint(peer.fingerprint)}"
                    setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                    textSize = 11.5f
                    typeface = Typeface.MONOSPACE
                },
            )
            val actions = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { topMargin = 16 }
            }
            val connectBtn = Button(this).apply {
                text = "Reconnect"
                isAllCaps = false
                textSize = 12f
                stateListAnimator = null
                setTextColor(0xFFFFFFFF.toInt())
                setBackgroundResource(R.drawable.bg_btn_primary)
                layoutParams = LinearLayout.LayoutParams(0, 96, 1f).apply { marginEnd = 12 }
                setOnClickListener { connectToPeer(peer) }
            }
            val forgetBtn = Button(this).apply {
                text = "Forget"
                isAllCaps = false
                textSize = 12f
                stateListAnimator = null
                setTextColor(ContextCompat.getColor(context, R.color.danger))
                setBackgroundResource(R.drawable.bg_btn_danger)
                layoutParams = LinearLayout.LayoutParams(0, 96, 0.7f)
                setOnClickListener {
                    AlertDialog.Builder(this@MainActivity)
                        .setTitle("Forget ${peer.name}?")
                        .setMessage("Removes its pinned certificate. You will need to re-pair to reconnect.")
                        .setPositiveButton("Forget") { _, _ ->
                            if (sessionManager.currentSession?.peerDeviceId == peer.deviceId) {
                                sessionManager.disconnect("Peer forgotten.")
                            }
                            store.removePairedPeer(peer.deviceId)
                            store.logAudit("link", "warning", "Peer forgotten", "Removed pin for ${peer.name}.")
                            renderPairedPeers()
                            renderSessionState()
                            renderAuditLog()
                        }
                        .setNegativeButton("Cancel", null)
                        .show()
                }
            }
            actions.addView(connectBtn)
            actions.addView(forgetBtn)
            card.addView(actions)
            pairedPeersContainer.addView(card)
        }
    }

    private fun renderClipboardHistory() {
        val items = store.getClipboardHistory()
        clipboardHistoryContainer.removeAllViews()
        noClipboardHistoryText.visibility = if (items.isEmpty()) View.VISIBLE else View.GONE

        for (item in items) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundResource(R.drawable.bg_item)
                setPadding(28, 20, 28, 20)
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { bottomMargin = 14 }
            }
            val dirColor = when (item.direction) {
                "received" -> R.color.success
                "sent" -> R.color.primary_strong
                else -> R.color.fg_subtle
            }
            row.addView(
                TextView(this).apply {
                    text = "${item.direction.uppercase(Locale.US)} · ${item.peerName} · ${timeFmt.format(Date(item.ts))}"
                    setTextColor(ContextCompat.getColor(context, dirColor))
                    textSize = 10.5f
                    typeface = Typeface.MONOSPACE
                },
            )
            row.addView(
                TextView(this).apply {
                    text = item.text
                    maxLines = 3
                    setTextColor(ContextCompat.getColor(context, R.color.fg))
                    textSize = 13f
                    setPadding(0, 6, 0, 10)
                },
            )
            val actions = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
            }
            actions.addView(
                Button(this).apply {
                    text = "Copy"
                    isAllCaps = false
                    textSize = 11.5f
                    stateListAnimator = null
                    setTextColor(ContextCompat.getColor(context, R.color.fg))
                    setBackgroundResource(R.drawable.bg_btn_secondary)
                    layoutParams = LinearLayout.LayoutParams(0, 82, 1f).apply { marginEnd = 10 }
                    setOnClickListener { copyToClipboard("MIRRORA", item.text, "Copied entry") }
                },
            )
            actions.addView(
                Button(this).apply {
                    text = "Delete"
                    isAllCaps = false
                    textSize = 11.5f
                    stateListAnimator = null
                    setTextColor(ContextCompat.getColor(context, R.color.danger))
                    setBackgroundResource(R.drawable.bg_btn_danger)
                    layoutParams = LinearLayout.LayoutParams(0, 82, 0.7f)
                    setOnClickListener {
                        store.deleteClipboardItem(item.id)
                        renderClipboardHistory()
                    }
                },
            )
            row.addView(actions)
            clipboardHistoryContainer.addView(row)
        }
    }

    private fun renderAuditLog() {
        val entries = store.getAuditLog().take(25)
        auditLogContainer.removeAllViews()
        if (entries.isEmpty()) {
            auditLogContainer.addView(
                TextView(this).apply {
                    text = "No audit events recorded yet."
                    setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                    textSize = 12f
                },
            )
            return
        }
        for (e in entries) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundResource(R.drawable.bg_item)
                setPadding(24, 16, 24, 16)
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { bottomMargin = 10 }
            }
            val color = when (e.severity) {
                "critical" -> R.color.danger
                "warning" -> R.color.warning
                else -> R.color.fg_subtle
            }
            row.addView(
                TextView(this).apply {
                    text = "${timeFmt.format(Date(e.ts))} · ${e.category.uppercase(Locale.US)} · ${e.action}"
                    setTextColor(ContextCompat.getColor(context, color))
                    textSize = 11f
                    typeface = Typeface.MONOSPACE
                },
            )
            row.addView(
                TextView(this).apply {
                    text = e.detail
                    setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                    textSize = 12f
                },
            )
            auditLogContainer.addView(row)
        }
    }

    private fun refreshStatus() {
        currentIp = findLocalIpv4()
        ipText.text = currentIp ?: "Not on local Wi-Fi"
        deviceText.text = "${Build.MANUFACTURER} ${Build.MODEL} · Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})"
        val dm = resources.displayMetrics
        telemetryText.text = "${dm.widthPixels}x${dm.heightPixels} (${dm.densityDpi} dpi) · ${readBatteryLine()}"
        storageText.text = readStorageLine()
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

    private fun readStorageLine(): String {
        return try {
            val stat = StatFs(Environment.getDataDirectory().path)
            val availGb = stat.availableBytes / (1024.0 * 1024.0 * 1024.0)
            val totalGb = stat.totalBytes / (1024.0 * 1024.0 * 1024.0)
            String.format(Locale.US, "Storage: %.1f GB free / %.1f GB total", availGb, totalGb)
        } catch (_: Exception) {
            "Storage: unavailable"
        }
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

    private fun copyToClipboard(label: String, text: String, toastMsg: String) {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText(label, text))
        toast(toastMsg)
    }

    private fun readFromClipboard(): String? {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val clip = cm.primaryClip ?: return null
        if (clip.itemCount == 0) return null
        return clip.getItemAt(0).coerceToText(this)?.toString()
    }

    private fun openSettingsIntent(action: String) {
        try {
            startActivity(Intent(action))
        } catch (_: Exception) {
            startActivity(Intent(Settings.ACTION_SETTINGS))
        }
    }

    private fun toast(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
    }

    // ---- MirroraSessionManager.Listener ----

    override fun onStatusMessage(message: String) {
        runOnUiThread {
            linkStatusText.text = message
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.fg_muted))
        }
    }

    override fun onPaired(peer: MirroraSessionManager.SessionInfo) {
        runOnUiThread {
            val record = LocalStore.PairedPeer(
                deviceId = peer.peerDeviceId,
                name = peer.peerName,
                platform = peer.peerPlatform,
                fingerprint = peer.peerFingerprint,
                host = peer.host,
                port = peer.port,
                pairedAtMs = System.currentTimeMillis(),
                clipboardSync = store.clipboardSyncEnabled,
            )
            store.savePairedPeer(record)
            store.logAudit(
                "link",
                "info",
                "Paired with PC",
                "${peer.peerName} (${LinkProtocol.shortFingerprint(peer.peerFingerprint)}) pinned over TLS 1.3.",
            )
            linkStatusText.text = "Paired and connected to ${peer.peerName}!"
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.success))
            renderPairedPeers()
            renderAuditLog()
            toast("Paired with ${peer.peerName}")
        }
    }

    override fun onConnected(session: MirroraSessionManager.SessionInfo) {
        runOnUiThread {
            store.logAudit(
                "link",
                "info",
                "Link connected",
                "Mutual TLS 1.3 session active with ${session.peerName}.",
            )
            linkStatusText.text = "Connected to ${session.peerName} over pinned mutual TLS 1.3."
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.success))
            renderSessionState()
            renderAuditLog()
        }
    }

    override fun onDisconnected(reason: String) {
        runOnUiThread {
            linkStatusText.text = "Disconnected: $reason"
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.fg_muted))
            renderSessionState()
        }
    }

    override fun onLatencyMeasured(rttMs: Long) {
        runOnUiThread {
            renderSessionState()
        }
    }

    override fun onClipboardReceived(text: String, mime: String, fromName: String) {
        runOnUiThread {
            if (!store.clipboardSyncEnabled || store.isPrivacyLocked) {
                sessionManager.sendClipboardAck(false, "Clipboard sync is disabled on Android.")
                return@runOnUiThread
            }
            if (text.toByteArray(Charsets.UTF_8).size > LinkProtocol.MAX_CLIPBOARD_BYTES || text.contains('\u0000')) {
                sessionManager.sendClipboardAck(false, "Clipboard text rejected (size or invalid character).")
                return@runOnUiThread
            }
            lastReceivedText = text
            receivedBannerCard.visibility = View.VISIBLE
            receivedBannerMeta.text = "RECEIVED FROM ${fromName.uppercase(Locale.US)}"
            receivedBannerText.text = text
            store.addClipboardItem(text, "received", fromName)
            store.logAudit("clipboard", "info", "Clipboard received", "Received ${text.toByteArray(Charsets.UTF_8).size} bytes from $fromName.")
            if (store.clipboardAutoCopy) {
                copyToClipboard("MIRRORA", text, "Received & copied from $fromName")
            } else {
                toast("Received clipboard text from $fromName")
            }
            sessionManager.sendClipboardAck(true, null)
            renderClipboardHistory()
            renderAuditLog()
        }
    }

    override fun onClipboardAck(ok: Boolean, error: String?) {
        runOnUiThread {
            if (ok) {
                clipboardStatusText.text = "Delivered to PC."
                clipboardStatusText.setTextColor(ContextCompat.getColor(this, R.color.success))
            } else {
                clipboardStatusText.text = "PC rejected clipboard: ${error ?: "unknown reason"}"
                clipboardStatusText.setTextColor(ContextCompat.getColor(this, R.color.danger))
            }
        }
    }

    override fun onError(message: String) {
        runOnUiThread {
            linkStatusText.text = message
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.danger))
            store.logAudit("link", "warning", "Link error", message)
            renderSessionState()
            renderAuditLog()
        }
    }
}
