package app.mirrora.companion

import android.Manifest
import android.app.DownloadManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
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
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.app.AppCompatDelegate
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.widget.TextViewCompat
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
    private lateinit var mainScroll: ScrollView

    // 5 Tabs
    private lateinit var tabOverview: LinearLayout
    private lateinit var tabDevices: LinearLayout
    private lateinit var tabLink: LinearLayout
    private lateinit var tabClipboard: LinearLayout
    private lateinit var tabSecurity: LinearLayout

    private lateinit var navOverviewBtn: Button
    private lateinit var navDevicesBtn: Button
    private lateinit var navLinkBtn: Button
    private lateinit var navClipboardBtn: Button
    private lateinit var navSecurityBtn: Button

    // Sub-views inside Security tab
    private lateinit var subSecurityBtn: Button
    private lateinit var subSettingsBtn: Button
    private lateinit var subViewSecurity: LinearLayout
    private lateinit var subViewSettings: LinearLayout

    // Overview views
    private lateinit var homeRttText: TextView
    private lateinit var homeConnectionTitle: TextView
    private lateinit var homeConnectionDetail: TextView
    private lateinit var homeQuickConnectBtn: Button
    private lateinit var ipText: TextView
    private lateinit var deviceText: TextView
    private lateinit var telemetryText: TextView
    private lateinit var storageText: TextView
    private lateinit var overviewActivityContainer: LinearLayout

    // Devices views
    private lateinit var noPairedPeersText: TextView
    private lateinit var pairedPeersContainer: LinearLayout

    // Link views
    private lateinit var hyperOsWarningCard: LinearLayout
    private lateinit var activeSessionCard: LinearLayout
    private lateinit var sessionRttBadge: TextView
    private lateinit var sessionPeerName: TextView
    private lateinit var sessionPeerDetail: TextView
    private lateinit var linkErrorCard: LinearLayout
    private lateinit var linkErrorTitle: TextView
    private lateinit var linkErrorDetail: TextView
    private lateinit var linkErrorHint: TextView
    private lateinit var pairUriInput: EditText
    private lateinit var linkStatusText: TextView
    private lateinit var discoverBtn: Button
    private lateinit var discoveryHintText: TextView
    private lateinit var discoveredPeersContainer: LinearLayout

    // Clipboard views
    private lateinit var receivedBannerCard: LinearLayout
    private lateinit var receivedBannerMeta: TextView
    private lateinit var receivedBannerText: TextView
    private lateinit var clipboardSyncToggle: CheckBox
    private lateinit var clipboardAutoCopyToggle: CheckBox
    private lateinit var clipboardInput: EditText
    private lateinit var clipboardByteCount: TextView
    private lateinit var clipboardStatusText: TextView
    private lateinit var clipboardSearchInput: EditText
    private lateinit var noClipboardHistoryText: TextView
    private lateinit var clipboardHistoryContainer: LinearLayout

    // Security & Settings views
    private lateinit var identityNameText: TextView
    private lateinit var identityFingerprintText: TextView
    private lateinit var pinStatusText: TextView
    private lateinit var auditLogContainer: LinearLayout
    private lateinit var themeDarkBtn: Button
    private lateinit var themeLightBtn: Button
    private lateinit var autoReconnectToggle: CheckBox
    private lateinit var keepAliveToggle: CheckBox
    private lateinit var lowResourceToggle: CheckBox
    private lateinit var reduceMotionToggle: CheckBox
    private lateinit var auditRetentionBtn: Button
    private lateinit var hyperOsBatteryStatusText: TextView

    // Privacy lock overlay
    private lateinit var privacyLockOverlay: LinearLayout
    private lateinit var unlockPinInput: EditText
    private lateinit var unlockErrorText: TextView

    private var currentIp: String? = null
    private var lastReceivedText: String? = null
    private var currentTab: String = "overview"
    private var clipboardQuery: String = ""

    private val qrScannerLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        if (result.resultCode == RESULT_OK) {
            val uri = result.data?.getStringExtra(QrScanActivity.EXTRA_PAIR_URI).orEmpty()
            if (uri.isNotBlank()) {
                selectTab("link")
                pairUriInput.setText(uri)
                attemptUriPairing(uri)
            }
        } else if (result.data?.getBooleanExtra(QrScanActivity.EXTRA_USE_MANUAL, false) == true) {
            selectTab("link")
            runLanDiscovery()
            showManualPairDialog(null)
        }
    }

    private val notifPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { /* Optional notification permission; service still operates safely */ }

    private val exportAuditLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        try {
            val json = store.exportAuditJson()
            contentResolver.openOutputStream(uri)?.use { out ->
                out.write(json.toByteArray(Charsets.UTF_8))
            }
            toast("Audit log exported")
        } catch (e: Exception) {
            toast("Export failed: ${e.message}")
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        val storageKey = MirroraKeyStore.getOrCreateStorageKey()
        store = LocalStore(this, storageKey)
        applySavedTheme(recreateIfNeeded = false)

        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        setContentView(R.layout.activity_main)
        applySystemBarInsets()

        identity = MirroraKeyStore.getOrCreateIdentity()
        localDeviceId = store.getOrCreateDeviceId()
        if (identity.autoUpgraded) {
            store.logAudit(
                "security",
                "warning",
                "Identity upgraded for TLS 1.3",
                "Regenerated device key with DIGEST_NONE so Android Keystore supports TLS 1.3 mutual auth (${LinkProtocol.shortFingerprint(identity.fingerprintHex)}).",
            )
        }

        MirroraLinkRuntime.init(this, store, identity)
        sessionManager = MirroraLinkRuntime.sessionManager!!
        MirroraLinkRuntime.setUiListener(this)

        bindViews()
        wireActions()

        renderIdentity()
        renderSettingsUi()
        refreshStatus()
        renderPairedPeers()
        renderClipboardHistory()
        renderAuditLog()
        renderSessionState()
        renderPrivacyLockOverlay()
        renderHyperOsStatus()

        handleDeepLink(intent)

        // Opt-in auto-reconnect on launch if unlocked and a paired peer exists.
        if (!store.isPrivacyLocked && store.autoReconnectEnabled && !sessionManager.isConnected()) {
            store.getPairedPeers().firstOrNull { it.autoReconnect }?.let { peer ->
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
        MirroraLinkRuntime.setUiListener(this)
        refreshStatus()
        renderSessionState()
        renderHyperOsStatus()
        renderPrivacyLockOverlay()
    }

    override fun onDestroy() {
        // Detach UI listener only; MirroraLinkService keeps the TLS 1.3 session alive.
        MirroraLinkRuntime.setUiListener(null)
        discoveryExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun applySavedTheme(recreateIfNeeded: Boolean) {
        val desired = if (store.themeMode == "light") {
            AppCompatDelegate.MODE_NIGHT_NO
        } else {
            AppCompatDelegate.MODE_NIGHT_YES
        }
        if (AppCompatDelegate.getDefaultNightMode() != desired) {
            AppCompatDelegate.setDefaultNightMode(desired)
            if (recreateIfNeeded) recreate()
        }
    }

    private fun bindViews() {
        headerStatusPill = findViewById(R.id.headerStatusPill)
        mainScroll = findViewById(R.id.mainScroll)

        tabOverview = findViewById(R.id.tabOverview)
        tabDevices = findViewById(R.id.tabDevices)
        tabLink = findViewById(R.id.tabLink)
        tabClipboard = findViewById(R.id.tabClipboard)
        tabSecurity = findViewById(R.id.tabSecurity)

        navOverviewBtn = findViewById(R.id.navOverviewBtn)
        navDevicesBtn = findViewById(R.id.navDevicesBtn)
        navLinkBtn = findViewById(R.id.navLinkBtn)
        navClipboardBtn = findViewById(R.id.navClipboardBtn)
        navSecurityBtn = findViewById(R.id.navSecurityBtn)

        subSecurityBtn = findViewById(R.id.subSecurityBtn)
        subSettingsBtn = findViewById(R.id.subSettingsBtn)
        subViewSecurity = findViewById(R.id.subViewSecurity)
        subViewSettings = findViewById(R.id.subViewSettings)

        homeRttText = findViewById(R.id.homeRttText)
        homeConnectionTitle = findViewById(R.id.homeConnectionTitle)
        homeConnectionDetail = findViewById(R.id.homeConnectionDetail)
        homeQuickConnectBtn = findViewById(R.id.homeQuickConnectBtn)
        ipText = findViewById(R.id.ipText)
        deviceText = findViewById(R.id.deviceText)
        telemetryText = findViewById(R.id.telemetryText)
        storageText = findViewById(R.id.storageText)
        overviewActivityContainer = findViewById(R.id.overviewActivityContainer)

        noPairedPeersText = findViewById(R.id.noPairedPeersText)
        pairedPeersContainer = findViewById(R.id.pairedPeersContainer)

        hyperOsWarningCard = findViewById(R.id.hyperOsWarningCard)
        activeSessionCard = findViewById(R.id.activeSessionCard)
        sessionRttBadge = findViewById(R.id.sessionRttBadge)
        sessionPeerName = findViewById(R.id.sessionPeerName)
        sessionPeerDetail = findViewById(R.id.sessionPeerDetail)
        linkErrorCard = findViewById(R.id.linkErrorCard)
        linkErrorTitle = findViewById(R.id.linkErrorTitle)
        linkErrorDetail = findViewById(R.id.linkErrorDetail)
        linkErrorHint = findViewById(R.id.linkErrorHint)
        pairUriInput = findViewById(R.id.pairUriInput)
        linkStatusText = findViewById(R.id.linkStatusText)
        discoverBtn = findViewById(R.id.discoverBtn)
        discoveryHintText = findViewById(R.id.discoveryHintText)
        discoveredPeersContainer = findViewById(R.id.discoveredPeersContainer)

        receivedBannerCard = findViewById(R.id.receivedBannerCard)
        receivedBannerMeta = findViewById(R.id.receivedBannerMeta)
        receivedBannerText = findViewById(R.id.receivedBannerText)
        clipboardSyncToggle = findViewById(R.id.clipboardSyncToggle)
        clipboardAutoCopyToggle = findViewById(R.id.clipboardAutoCopyToggle)
        clipboardInput = findViewById(R.id.clipboardInput)
        clipboardByteCount = findViewById(R.id.clipboardByteCount)
        clipboardStatusText = findViewById(R.id.clipboardStatusText)
        clipboardSearchInput = findViewById(R.id.clipboardSearchInput)
        noClipboardHistoryText = findViewById(R.id.noClipboardHistoryText)
        clipboardHistoryContainer = findViewById(R.id.clipboardHistoryContainer)

        identityNameText = findViewById(R.id.identityNameText)
        identityFingerprintText = findViewById(R.id.identityFingerprintText)
        pinStatusText = findViewById(R.id.pinStatusText)
        auditLogContainer = findViewById(R.id.auditLogContainer)
        themeDarkBtn = findViewById(R.id.themeDarkBtn)
        themeLightBtn = findViewById(R.id.themeLightBtn)
        autoReconnectToggle = findViewById(R.id.autoReconnectToggle)
        keepAliveToggle = findViewById(R.id.keepAliveToggle)
        lowResourceToggle = findViewById(R.id.lowResourceToggle)
        reduceMotionToggle = findViewById(R.id.reduceMotionToggle)
        auditRetentionBtn = findViewById(R.id.auditRetentionBtn)
        hyperOsBatteryStatusText = findViewById(R.id.hyperOsBatteryStatusText)

        privacyLockOverlay = findViewById(R.id.privacyLockOverlay)
        unlockPinInput = findViewById(R.id.unlockPinInput)
        unlockErrorText = findViewById(R.id.unlockErrorText)
    }

    private fun wireActions() {
        // 5-tab bottom navigation
        navOverviewBtn.setOnClickListener { selectTab("overview") }
        navDevicesBtn.setOnClickListener { selectTab("devices") }
        navLinkBtn.setOnClickListener { selectTab("link") }
        navClipboardBtn.setOnClickListener { selectTab("clipboard") }
        navSecurityBtn.setOnClickListener { selectTab("security") }

        // Header
        findViewById<View>(R.id.headerScanBtn).setOnClickListener { launchQrScanner() }
        findViewById<View>(R.id.headerLockBtn).setOnClickListener { lockApp() }

        // Security sub-switcher
        subSecurityBtn.setOnClickListener { selectSecuritySub("security") }
        subSettingsBtn.setOnClickListener { selectSecuritySub("settings") }

        // Overview
        homeQuickConnectBtn.setOnClickListener {
            if (sessionManager.isConnected()) {
                showRemoteControlDialog()
            } else {
                val last = store.getPairedPeers().firstOrNull()
                if (last != null) {
                    selectTab("link")
                    connectToPeer(last)
                } else {
                    launchQrScanner()
                }
            }
        }
        findViewById<Button>(R.id.homeOpenShareBtn).setOnClickListener { selectTab("clipboard") }
        findViewById<Button>(R.id.copyIpBtn).setOnClickListener {
            val ip = currentIp
            if (ip == null) toast("No local Wi-Fi IP detected.") else copyToClipboard("MIRRORA IP", ip, "Copied $ip")
        }
        findViewById<Button>(R.id.refreshBtn).setOnClickListener {
            refreshStatus()
            renderHyperOsStatus()
            toast("Status refreshed")
        }
        findViewById<Button>(R.id.wirelessDebugBtn).setOnClickListener {
            openWirelessDebugging()
        }
        findViewById<Button>(R.id.devOptionsBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        }
        findViewById<Button>(R.id.aboutPhoneBtn).setOnClickListener {
            openSettingsIntent(Settings.ACTION_DEVICE_INFO_SETTINGS)
        }

        // Devices
        findViewById<Button>(R.id.devicesAddBtn).setOnClickListener {
            selectTab("link")
            launchQrScanner()
        }

        // Link (Connectivity)
        findViewById<Button>(R.id.hyperOsOpenGuideBtn).setOnClickListener {
            selectTab("security")
            selectSecuritySub("settings")
        }
        findViewById<Button>(R.id.scanQrPrimaryBtn).setOnClickListener { launchQrScanner() }
        findViewById<Button>(R.id.pingSessionBtn).setOnClickListener {
            if (sessionManager.isConnected()) {
                sessionManager.sendPing()
                toast("Ping sent")
            }
        }
        findViewById<Button>(R.id.disconnectSessionBtn).setOnClickListener {
            MirroraLinkRuntime.manualDisconnect("Closed by user on Android.")
            store.logAudit("link", "info", "Session closed", "Disconnected from PC manually.")
            renderAuditLog()
            renderSessionState()
        }
        findViewById<Button>(R.id.pairLinkBtn).setOnClickListener {
            attemptUriPairing(pairUriInput.text?.toString().orEmpty())
        }
        findViewById<Button>(R.id.pasteUriBtn).setOnClickListener {
            val text = readFromClipboard()
            if (text.isNullOrBlank()) toast("Clipboard is empty.") else pairUriInput.setText(text.trim())
        }
        findViewById<Button>(R.id.manualPairBtn).setOnClickListener {
            showManualPairDialog(null)
        }
        discoverBtn.setOnClickListener { runLanDiscovery() }

        // Clipboard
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
        clipboardSearchInput.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                clipboardQuery = s?.toString().orEmpty().trim()
                renderClipboardHistory()
            }
        })
        findViewById<Button>(R.id.copyReceivedBtn).setOnClickListener {
            lastReceivedText?.takeIf { it.isNotEmpty() }?.let { copyToClipboard("MIRRORA", it, "Copied received text") }
        }
        findViewById<Button>(R.id.sendClipboardBtn).setOnClickListener { sendClipboardText() }
        findViewById<Button>(R.id.pasteFromPhoneBtn).setOnClickListener {
            val text = readFromClipboard()
            if (text.isNullOrBlank()) toast("Android clipboard is empty.") else clipboardInput.setText(text)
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

        // Security Center
        findViewById<Button>(R.id.copyFingerprintBtn).setOnClickListener {
            copyToClipboard("MIRRORA Fingerprint", LinkProtocol.formatFingerprint(identity.fingerprintHex), "Copied SHA-256 fingerprint")
        }
        findViewById<Button>(R.id.editDeviceNameBtn).setOnClickListener { showRenameDeviceDialog() }
        findViewById<Button>(R.id.rotateIdentityBtn).setOnClickListener { showRotateIdentityDialog() }
        findViewById<Button>(R.id.setPinBtn).setOnClickListener { showSetPinDialog() }
        findViewById<Button>(R.id.lockNowBtn).setOnClickListener { lockApp() }
        findViewById<Button>(R.id.appInfoBtn).setOnClickListener { HyperOsHelper.openAppDetails(this) }
        findViewById<Button>(R.id.exportAuditBtn).setOnClickListener {
            exportAuditLauncher.launch("mirrora-android-audit.json")
        }
        findViewById<Button>(R.id.clearAuditBtn).setOnClickListener {
            store.clearAuditLog()
            renderAuditLog()
            toast("Audit log cleared")
        }

        // Settings & HyperOS
        themeDarkBtn.setOnClickListener {
            store.themeMode = "dark"
            applySavedTheme(recreateIfNeeded = true)
        }
        themeLightBtn.setOnClickListener {
            store.themeMode = "light"
            applySavedTheme(recreateIfNeeded = true)
        }
        autoReconnectToggle.setOnCheckedChangeListener { _, checked ->
            store.autoReconnectEnabled = checked
        }
        keepAliveToggle.setOnCheckedChangeListener { _, checked ->
            store.keepAliveInBackground = checked
            if (checked) {
                maybeRequestNotificationPermission()
            } else {
                MirroraLinkService.stop(this)
            }
        }
        lowResourceToggle.setOnCheckedChangeListener { _, checked ->
            store.lowResourceMode = checked
        }
        reduceMotionToggle.setOnCheckedChangeListener { _, checked ->
            store.reduceMotion = checked
        }
        auditRetentionBtn.setOnClickListener {
            val options = arrayOf("7 days", "30 days", "90 days", "365 days")
            val values = intArrayOf(7, 30, 90, 365)
            AlertDialog.Builder(this)
                .setTitle("Audit log retention")
                .setItems(options) { _, idx ->
                    store.auditRetentionDays = values[idx]
                    renderSettingsUi()
                    renderAuditLog()
                }
                .show()
        }
        findViewById<Button>(R.id.hyperOsAutostartBtn).setOnClickListener {
            HyperOsHelper.openAutostartSettings(this)
        }
        findViewById<Button>(R.id.hyperOsBatteryBtn).setOnClickListener {
            HyperOsHelper.openBatterySettings(this)
        }
        findViewById<Button>(R.id.hyperOsAppInfoBtn).setOnClickListener {
            HyperOsHelper.openAppDetails(this)
        }
        findViewById<Button>(R.id.copyDiagnosticsBtn).setOnClickListener {
            copyToClipboard("MIRRORA Diagnostics", buildDiagnosticsReport(), "Copied diagnostics snapshot")
        }

        // Privacy lock overlay
        findViewById<Button>(R.id.unlockBtn).setOnClickListener { attemptUnlock() }
    }

    private fun launchQrScanner() {
        if (store.isPrivacyLocked) {
            toast("Unlock MIRRORA before pairing.")
            return
        }
        qrScannerLauncher.launch(Intent(this, QrScanActivity::class.java))
    }

    private var notifPrompted = false

    private fun maybeRequestNotificationPermission() {
        if (notifPrompted) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                notifPrompted = true
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }

    private fun selectTab(tab: String) {
        currentTab = tab
        tabOverview.visibility = if (tab == "overview") View.VISIBLE else View.GONE
        tabDevices.visibility = if (tab == "devices") View.VISIBLE else View.GONE
        tabLink.visibility = if (tab == "link") View.VISIBLE else View.GONE
        tabClipboard.visibility = if (tab == "clipboard") View.VISIBLE else View.GONE
        tabSecurity.visibility = if (tab == "security") View.VISIBLE else View.GONE
        mainScroll.scrollTo(0, 0)

        val navs = listOf(
            "overview" to navOverviewBtn,
            "devices" to navDevicesBtn,
            "link" to navLinkBtn,
            "clipboard" to navClipboardBtn,
            "security" to navSecurityBtn,
        )
        for ((id, btn) in navs) {
            val active = id == tab
            btn.setBackgroundResource(if (active) R.drawable.bg_btn_secondary else android.R.color.transparent)
            val color = ContextCompat.getColor(this, if (active) R.color.fg else R.color.fg_muted)
            val iconColor = ContextCompat.getColor(this, if (active) R.color.primary_strong else R.color.fg_muted)
            btn.setTextColor(color)
            TextViewCompat.setCompoundDrawableTintList(btn, android.content.res.ColorStateList.valueOf(iconColor))
            btn.typeface = if (active) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
        }
    }

    private fun selectSecuritySub(sub: String) {
        val isSec = sub == "security"
        subViewSecurity.visibility = if (isSec) View.VISIBLE else View.GONE
        subViewSettings.visibility = if (isSec) View.GONE else View.VISIBLE

        subSecurityBtn.setBackgroundResource(if (isSec) R.drawable.bg_btn_secondary else android.R.color.transparent)
        subSecurityBtn.setTextColor(ContextCompat.getColor(this, if (isSec) R.color.fg else R.color.fg_muted))
        subSecurityBtn.typeface = if (isSec) Typeface.DEFAULT_BOLD else Typeface.DEFAULT

        subSettingsBtn.setBackgroundResource(if (!isSec) R.drawable.bg_btn_secondary else android.R.color.transparent)
        subSettingsBtn.setTextColor(ContextCompat.getColor(this, if (!isSec) R.color.fg else R.color.fg_muted))
        subSettingsBtn.typeface = if (!isSec) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
    }

    private fun handleDeepLink(intent: Intent?) {
        if (intent == null) return
        val sharedText = intent.getStringExtra(ShareReceiveActivity.EXTRA_SHARED_TEXT)
        if (!sharedText.isNullOrBlank()) {
            intent.removeExtra(ShareReceiveActivity.EXTRA_SHARED_TEXT)
            if (store.isPrivacyLocked) {
                toast("Unlock MIRRORA before sending.")
                return
            }
            selectTab("clipboard")
            clipboardInput.setText(sharedText)
            if (sessionManager.isConnected()) {
                try {
                    sessionManager.sendClipboard(sharedText)
                    toast("Sent over TLS 1.3 Link")
                } catch (e: Exception) {
                    toast("Could not send: ${e.message}")
                }
            } else {
                toast("Connect to your PC to send this clipboard text.")
            }
            return
        }
        val sharedUriStr = intent.getStringExtra(ShareReceiveActivity.EXTRA_SHARED_URI)
        if (!sharedUriStr.isNullOrBlank()) {
            intent.removeExtra(ShareReceiveActivity.EXTRA_SHARED_URI)
            val mime = intent.getStringExtra(ShareReceiveActivity.EXTRA_SHARED_MIME) ?: "application/octet-stream"
            if (store.isPrivacyLocked) {
                toast("Unlock MIRRORA before sending files.")
                return
            }
            if (!sessionManager.isConnected()) {
                selectTab("link")
                toast("Connect to your PC first to send the shared file.")
                return
            }
            sendSharedUriOverLink(Uri.parse(sharedUriStr), mime)
            return
        }
        val data = intent.data ?: return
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

    private fun sendSharedUriOverLink(uri: Uri, mime: String) {
        discoveryExecutor.execute {
            try {
                val displayName = uri.lastPathSegment?.substringAfterLast('/')?.ifBlank { "shared-file" } ?: "shared-file"
                val safeName = LinkProtocol.sanitizeTransferFilename(displayName) ?: "shared-file"
                val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    ?: throw IllegalStateException("Cannot read shared file.")
                val sha = LinkProtocol.sha256Hex(bytes)
                val offer = LinkFileTransfer.validateOffer(
                    id = "and-${System.currentTimeMillis()}",
                    name = safeName,
                    size = bytes.size.toLong(),
                    mime = mime,
                    sha256 = sha,
                    chunkSize = LinkFileTransfer.DEFAULT_CHUNK_SIZE,
                )
                sessionManager.sendRawFrame(LinkFileTransfer.fileOfferFrame(offer))
                var offset = 0
                while (offset < bytes.size) {
                    val end = minOf(offset + offer.chunkSize, bytes.size)
                    val len = end - offset
                    val slice = bytes.copyOfRange(offset, end)
                    sessionManager.sendRawFrame(LinkFileTransfer.fileChunkFrame(offer.id, offset.toLong(), slice, len))
                    offset = end
                }
                runOnUiThread { toast("Sent $safeName over TLS 1.3 Link") }
            } catch (e: Exception) {
                runOnUiThread { toast("File send failed: ${e.message}") }
            }
        }
    }

    private fun showRemoteControlDialog() {
        if (!sessionManager.isConnected()) {
            toast("Connect to your PC first.")
            return
        }
        val items = arrayOf(
            "Play / Pause" to "play_pause",
            "Previous Track" to "prev",
            "Next Track" to "next",
            "Volume Up" to "vol_up",
            "Volume Down" to "vol_down",
            "Mute / Unmute" to "mute",
            "Next Slide" to "slide_next",
            "Previous Slide" to "slide_prev",
            "Start Presentation (F5)" to "slide_start",
            "End Presentation (Esc)" to "slide_end",
            "Stop Ringing" to "__stop_ring",
        )
        AlertDialog.Builder(this)
            .setTitle("Remote Control (TLS 1.3)")
            .setItems(items.map { it.first }.toTypedArray()) { _, which ->
                val action = items[which].second
                if (action == "__stop_ring") {
                    DeviceExtras.stopRing()
                } else {
                    sessionManager.sendRawFrame(LinkProtocol.remoteKeyFrame(action))
                }
            }
            .setNegativeButton("Close", null)
            .show()
    }

    private fun clearLinkError() {
        linkErrorCard.visibility = View.GONE
    }

    private fun showLinkError(rawMessage: String, targetHost: String? = MirroraLinkRuntime.lastTargetHost, targetPort: Int = MirroraLinkRuntime.lastTargetPort) {
        val friendly = LinkErrorClassifier.classify(rawMessage, currentIp ?: findLocalIpv4(), targetHost, targetPort)
        linkErrorCard.visibility = View.VISIBLE
        linkErrorTitle.text = friendly.title
        linkErrorDetail.text = friendly.detail
        linkErrorHint.text = friendly.actionHint
        linkStatusText.text = friendly.title
        linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.danger))
    }

    private fun attemptUriPairing(rawUri: String) {
        clearLinkError()
        val payload = try {
            LinkProtocol.parsePairingUri(rawUri)
        } catch (e: Exception) {
            showLinkError("Invalid pairing URI: ${e.message}")
            return
        }
        if (!LinkProtocol.isLocalHostOrIpLiteral(payload.host)) {
            showLinkError("Blocked non-local address: ${payload.host}", payload.host, payload.port)
            store.logAudit("security", "warning", "Non-LAN pairing blocked", "Refused host ${payload.host}")
            renderAuditLog()
            return
        }
        if (store.keepAliveInBackground) maybeRequestNotificationPermission()
        MirroraLinkRuntime.markManualPairing(payload.host, payload.port)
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
                val rawHost = hostInput.text.toString().trim()
                val rawPort = portInput.text.toString().trim()
                val parsedPortFromHost = if (!rawHost.startsWith("[") && rawHost.count { it == ':' } == 1) {
                    rawHost.substringAfter(':').toIntOrNull()?.takeIf { it in 1..65535 }
                } else {
                    null
                }
                val host = try {
                    LinkProtocol.validateHost(rawHost)
                } catch (e: Exception) {
                    showLinkError(e.message ?: "Enter a valid local IP address.", rawHost, LinkProtocol.LINK_PORT)
                    return@setPositiveButton
                }
                val port = rawPort.toIntOrNull()?.takeIf { it in 1..65535 }
                    ?: parsedPortFromHost
                    ?: LinkProtocol.LINK_PORT
                val code = codeInput.text.toString().trim()
                val fpRaw = fpInput.text.toString().trim()
                if (code.length != 6 || !code.all { it in '0'..'9' }) {
                    showLinkError("Incorrect pairing code: must be exactly 6 digits.", host, port)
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
                clearLinkError()
                if (store.keepAliveInBackground) maybeRequestNotificationPermission()
                MirroraLinkRuntime.markManualPairing(host, port)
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
        clearLinkError()
        if (store.keepAliveInBackground) maybeRequestNotificationPermission()
        MirroraLinkRuntime.markManualConnect(peer)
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
                    discoveryHintText.text = "No PCs answered. Confirm: (1) Link listener is started on Windows, (2) same Wi-Fi (not Guest), (3) Windows Firewall allows UDP ${LinkProtocol.DISCOVERY_PORT}."
                    return@runOnUiThread
                }
                discoveryHintText.text = "Found ${peers.size} PC(s). Tap one to enter its 6-digit pairing code:"
                for (peer in peers) {
                    val row = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                        setBackgroundResource(R.drawable.bg_item)
                        setPadding(30, 22, 30, 22)
                        layoutParams = LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { bottomMargin = 14 }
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
        val peer = store.getPairedPeers().firstOrNull { it.deviceId == session.peerDeviceId }
        if (peer != null && !peer.clipboardSync) {
            clipboardStatusText.text = "Clipboard sync is turned off for ${peer.displayName()} in Devices."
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
        MirroraLinkRuntime.manualDisconnect("Emergency Privacy Lock activated.")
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
            hint = "4–64 chars (blank to remove PIN)"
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

    private fun showRenamePeerDialog(peer: LocalStore.PairedPeer) {
        val input = EditText(this).apply {
            hint = peer.name
            setText(peer.alias.orEmpty())
            inputType = InputType.TYPE_CLASS_TEXT
            setTextColor(ContextCompat.getColor(context, R.color.fg))
        }
        val wrap = LinearLayout(this).apply {
            setPadding(48, 24, 48, 8)
            addView(input, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        AlertDialog.Builder(this)
            .setTitle("Set alias for ${peer.name}")
            .setView(wrap)
            .setPositiveButton("Save") { _, _ ->
                store.setPeerAlias(peer.deviceId, input.text?.toString())
                renderPairedPeers()
                renderSessionState()
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun showRotateIdentityDialog() {
        AlertDialog.Builder(this)
            .setTitle("Rotate device identity?")
            .setMessage("This generates a new ECDSA P-256 certificate in Android Keystore. Previously paired PCs will need to re-pair with this phone.")
            .setPositiveButton("Rotate") { _, _ ->
                MirroraLinkRuntime.manualDisconnect("Device identity rotated.")
                identity = MirroraKeyStore.rotateIdentity()
                MirroraLinkRuntime.identity = identity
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

    private fun renderSettingsUi() {
        clipboardSyncToggle.isChecked = store.clipboardSyncEnabled
        clipboardAutoCopyToggle.isChecked = store.clipboardAutoCopy
        autoReconnectToggle.isChecked = store.autoReconnectEnabled
        keepAliveToggle.isChecked = store.keepAliveInBackground
        lowResourceToggle.isChecked = store.lowResourceMode
        reduceMotionToggle.isChecked = store.reduceMotion
        auditRetentionBtn.text = "Audit retention: ${store.auditRetentionDays} days"

        val isDark = store.themeMode != "light"
        themeDarkBtn.setBackgroundResource(if (isDark) R.drawable.bg_btn_primary else R.drawable.bg_btn_secondary)
        themeDarkBtn.setTextColor(if (isDark) 0xFFFFFFFF.toInt() else ContextCompat.getColor(this, R.color.fg))
        themeLightBtn.setBackgroundResource(if (!isDark) R.drawable.bg_btn_primary else R.drawable.bg_btn_secondary)
        themeLightBtn.setTextColor(if (!isDark) 0xFFFFFFFF.toInt() else ContextCompat.getColor(this, R.color.fg))
    }

    private fun renderHyperOsStatus() {
        val ignoring = HyperOsHelper.isIgnoringBatteryOptimizations(this)
        val isXiaomi = HyperOsHelper.isXiaomiFamily()
        val label = if (isXiaomi) "HyperOS/MIUI device detected" else "Standard Android device"
        hyperOsBatteryStatusText.text = if (ignoring) {
            "✓ $label · Battery: Unrestricted"
        } else {
            "! $label · Battery: Restricted (recommended: No restrictions)"
        }
        hyperOsBatteryStatusText.setTextColor(
            ContextCompat.getColor(this, if (ignoring) R.color.success else R.color.warning),
        )
        hyperOsWarningCard.visibility = if (isXiaomi && !ignoring) View.VISIBLE else View.GONE
    }

    private fun renderPrivacyLockOverlay() {
        val locked = store.isPrivacyLocked
        privacyLockOverlay.visibility = if (locked) View.VISIBLE else View.GONE
        unlockPinInput.visibility = if (store.hasPin()) View.VISIBLE else View.GONE
    }

    private fun renderSessionState() {
        val s = sessionManager.currentSession
        if (s != null && sessionManager.isConnected()) {
            val peer = store.getPairedPeers().firstOrNull { it.deviceId == s.peerDeviceId }
            val displayName = peer?.displayName() ?: s.peerName
            val rttStr = s.lastRttMs?.let { "$it ms" } ?: "TLS 1.3"
            headerStatusPill.text = "Connected"
            headerStatusPill.setTextColor(ContextCompat.getColor(this, R.color.success))
            homeRttText.text = rttStr
            homeConnectionTitle.text = displayName
            homeConnectionDetail.text = "${s.host}:${s.port} · Pinned ${LinkProtocol.shortFingerprint(s.peerFingerprint)}"
            homeQuickConnectBtn.text = "View Session"

            activeSessionCard.visibility = View.VISIBLE
            sessionRttBadge.text = s.lastRttMs?.let { "$it ms" } ?: "— ms"
            sessionPeerName.text = displayName
            sessionPeerDetail.text = "${s.host}:${s.port} · ${s.peerPlatform}\n${LinkProtocol.shortFingerprint(s.peerFingerprint)}"
        } else {
            headerStatusPill.text = if (store.isPrivacyLocked) "Locked" else "Offline"
            headerStatusPill.setTextColor(ContextCompat.getColor(this, if (store.isPrivacyLocked) R.color.danger else R.color.fg_muted))
            homeRttText.text = "TLS 1.3"
            homeConnectionTitle.text = "Not connected to a PC"
            val hasPeers = store.getPairedPeers().isNotEmpty()
            homeConnectionDetail.text = if (hasPeers) {
                "Tap Reconnect below to connect to your saved PC over pinned TLS 1.3."
            } else {
                "Tap Scan QR to pair with Windows MIRRORA directly inside this app."
            }
            homeQuickConnectBtn.text = if (hasPeers) "Reconnect PC" else "Scan QR Code"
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
                setPadding(28, 22, 28, 22)
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { bottomMargin = 14 }
            }
            card.addView(
                TextView(this).apply {
                    text = "${peer.displayName()}  ·  TRUSTED"
                    setTextColor(ContextCompat.getColor(context, R.color.fg))
                    textSize = 14.5f
                    typeface = Typeface.DEFAULT_BOLD
                },
            )
            card.addView(
                TextView(this).apply {
                    text = "${peer.host}:${peer.port} · ${peer.platform}\nPin: ${LinkProtocol.shortFingerprint(peer.fingerprint)}"
                    setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                    textSize = 11.5f
                    typeface = Typeface.MONOSPACE
                },
            )

            // Per-device toggles (matching Windows Devices page)
            card.addView(
                CheckBox(this).apply {
                    text = "Allow clipboard sync with this PC"
                    isChecked = peer.clipboardSync
                    setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                    textSize = 12f
                    setOnCheckedChangeListener { _, checked ->
                        store.setPeerClipboardSync(peer.deviceId, checked)
                    }
                },
            )
            card.addView(
                CheckBox(this).apply {
                    text = "Auto-reconnect to this PC"
                    isChecked = peer.autoReconnect
                    setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                    textSize = 12f
                    setOnCheckedChangeListener { _, checked ->
                        store.setPeerAutoReconnect(peer.deviceId, checked)
                    }
                },
            )

            val actions = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { topMargin = 10 }
            }
            actions.addView(
                Button(this).apply {
                    text = "Reconnect"
                    isAllCaps = false
                    textSize = 11.5f
                    stateListAnimator = null
                    setTextColor(0xFFFFFFFF.toInt())
                    setBackgroundResource(R.drawable.bg_btn_primary)
                    layoutParams = LinearLayout.LayoutParams(0, 88, 1.1f).apply { marginEnd = 8 }
                    setOnClickListener {
                        selectTab("link")
                        connectToPeer(peer)
                    }
                },
            )
            actions.addView(
                Button(this).apply {
                    text = "Alias"
                    isAllCaps = false
                    textSize = 11.5f
                    stateListAnimator = null
                    setTextColor(ContextCompat.getColor(context, R.color.fg))
                    setBackgroundResource(R.drawable.bg_btn_secondary)
                    layoutParams = LinearLayout.LayoutParams(0, 88, 0.7f).apply { marginEnd = 8 }
                    setOnClickListener { showRenamePeerDialog(peer) }
                },
            )
            actions.addView(
                Button(this).apply {
                    text = "Forget"
                    isAllCaps = false
                    textSize = 11.5f
                    stateListAnimator = null
                    setTextColor(ContextCompat.getColor(context, R.color.danger))
                    setBackgroundResource(R.drawable.bg_btn_danger)
                    layoutParams = LinearLayout.LayoutParams(0, 88, 0.7f)
                    setOnClickListener {
                        AlertDialog.Builder(this@MainActivity)
                            .setTitle("Forget ${peer.displayName()}?")
                            .setMessage("Removes its pinned certificate. You will need to re-pair to reconnect.")
                            .setPositiveButton("Forget") { _, _ ->
                                if (sessionManager.currentSession?.peerDeviceId == peer.deviceId) {
                                    MirroraLinkRuntime.manualDisconnect("Peer forgotten.")
                                }
                                store.removePairedPeer(peer.deviceId)
                                store.logAudit("link", "warning", "Peer forgotten", "Removed pin for ${peer.displayName()}.")
                                renderPairedPeers()
                                renderSessionState()
                                renderAuditLog()
                            }
                            .setNegativeButton("Cancel", null)
                            .show()
                    }
                },
            )
            card.addView(actions)
            pairedPeersContainer.addView(card)
        }
    }

    private fun renderClipboardHistory() {
        val all = store.getClipboardHistory()
        val q = clipboardQuery.lowercase(Locale.US)
        val items = if (q.isEmpty()) all else all.filter { it.text.lowercase(Locale.US).contains(q) || it.peerName.lowercase(Locale.US).contains(q) }
        clipboardHistoryContainer.removeAllViews()
        noClipboardHistoryText.visibility = if (items.isEmpty()) View.VISIBLE else View.GONE
        noClipboardHistoryText.text = if (q.isEmpty()) "No clipboard history yet." else "No matches for \"$clipboardQuery\"."

        for (item in items) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundResource(R.drawable.bg_item)
                setPadding(24, 18, 24, 18)
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { bottomMargin = 12 }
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
            val actions = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            actions.addView(
                Button(this).apply {
                    text = "Copy"
                    isAllCaps = false
                    textSize = 11.5f
                    stateListAnimator = null
                    setTextColor(ContextCompat.getColor(context, R.color.fg))
                    setBackgroundResource(R.drawable.bg_btn_secondary)
                    layoutParams = LinearLayout.LayoutParams(0, 80, 1f).apply { marginEnd = 10 }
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
                    layoutParams = LinearLayout.LayoutParams(0, 80, 0.7f)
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
        val entries = store.getAuditLog()
        renderEventList(auditLogContainer, entries.take(30), "No audit events recorded yet.")
        renderEventList(overviewActivityContainer, entries.take(4), "No recent activity yet.")
    }

    private fun renderEventList(container: LinearLayout, entries: List<LocalStore.AuditEvent>, emptyText: String) {
        container.removeAllViews()
        if (entries.isEmpty()) {
            container.addView(
                TextView(this).apply {
                    text = emptyText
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
                setPadding(22, 14, 22, 14)
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply { bottomMargin = 8 }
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
                    textSize = 10.5f
                    typeface = Typeface.MONOSPACE
                },
            )
            row.addView(
                TextView(this).apply {
                    text = e.detail
                    setTextColor(ContextCompat.getColor(context, R.color.fg_muted))
                    textSize = 11.5f
                },
            )
            container.addView(row)
        }
    }

    private fun buildDiagnosticsReport(): String {
        val dm = resources.displayMetrics
        val s = sessionManager.currentSession
        return buildString {
            appendLine("MIRRORA Android Companion v0.3.1")
            appendLine("Device: ${Build.MANUFACTURER} ${Build.MODEL} (${Build.BRAND})")
            appendLine("Android: ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
            appendLine("Screen: ${dm.widthPixels}x${dm.heightPixels} (${dm.densityDpi} dpi)")
            appendLine("Battery: ${readBatteryLine()}")
            appendLine(readStorageLine())
            appendLine("Local IPv4: ${currentIp ?: "none"}")
            appendLine("HyperOS/Xiaomi: ${HyperOsHelper.isXiaomiFamily()}")
            appendLine("Battery unrestricted: ${HyperOsHelper.isIgnoringBatteryOptimizations(this@MainActivity)}")
            appendLine("Identity FP: ${LinkProtocol.shortFingerprint(identity.fingerprintHex)}")
            appendLine("Paired PCs: ${store.getPairedPeers().size}")
            appendLine("Link connected: ${sessionManager.isConnected()}${s?.let { " (${it.peerName} ${it.host}:${it.port}, rtt=${it.lastRttMs ?: "n/a"}ms)" } ?: ""}")
            appendLine("Auto-reconnect: ${store.autoReconnectEnabled} | Keep-alive FGS: ${store.keepAliveInBackground}")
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
        val temp = if (tempTenths > 0) " · ${tempTenths / 10}°C" else ""
        return "$pct ($state)$temp"
    }

    private fun applySystemBarInsets() {
        val root = findViewById<View>(R.id.rootContent)
        val header = findViewById<View>(R.id.headerBar)
        val bottomNav = findViewById<View>(R.id.bottomNavBar)
        val lockOverlay = findViewById<View>(R.id.privacyLockOverlay)

        val hLeft = header.paddingLeft
        val hTop = header.paddingTop
        val hRight = header.paddingRight
        val hBottom = header.paddingBottom

        val bLeft = bottomNav.paddingLeft
        val bTop = bottomNav.paddingTop
        val bRight = bottomNav.paddingRight
        val bBottom = bottomNav.paddingBottom

        val lLeft = lockOverlay.paddingLeft
        val lTop = lockOverlay.paddingTop
        val lRight = lockOverlay.paddingRight
        val lBottom = lockOverlay.paddingBottom

        ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
            )
            header.setPadding(hLeft + bars.left, hTop + bars.top, hRight + bars.right, hBottom)
            bottomNav.setPadding(bLeft + bars.left, bTop, bRight + bars.right, bBottom + bars.bottom)
            lockOverlay.setPadding(
                lLeft + bars.left,
                lTop + bars.top,
                lRight + bars.right,
                lBottom + bars.bottom,
            )
            insets
        }
        ViewCompat.requestApplyInsets(root)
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

    private fun openWirelessDebugging() {
        val candidates = listOf(
            Intent("android.settings.WIFI_DEBUGGING_SETTINGS"),
            Intent().apply {
                setClassName("com.android.settings", "com.android.settings.SubSettings")
                putExtra(":settings:show_fragment", "com.android.settings.development.WirelessDebuggingFragment")
            },
        )
        for (intent in candidates) {
            try {
                startActivity(intent)
                return
            } catch (_: Exception) {
                // Try next direct intent or fall back to Developer options.
            }
        }
        openSettingsIntent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        toast("Tap Wireless debugging inside Developer options")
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
            clearLinkError()
            linkStatusText.text = "Paired and connected to ${peer.peerName}!"
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.success))
            renderPairedPeers()
            renderAuditLog()
            toast("Paired with ${peer.peerName}")
        }
    }

    override fun onConnected(session: MirroraSessionManager.SessionInfo) {
        // Report real battery telemetry to PC over the encrypted TLS 1.3 channel.
        val appVer = try {
            packageManager.getPackageInfo(packageName, 0).versionName ?: "0.5.2"
        } catch (_: Exception) {
            "0.5.2"
        }
        sessionManager.sendRawFrame(DeviceExtras.batteryStatusFrame(this, appVer))
        runOnUiThread {
            clearLinkError()
            linkStatusText.text = "Connected to ${session.peerName} over pinned mutual TLS 1.3."
            linkStatusText.setTextColor(ContextCompat.getColor(this, R.color.success))
            renderSessionState()
            renderAuditLog()
        }
    }

    override fun onRingRequested(action: String) {
        runOnUiThread {
            if (store.isPrivacyLocked || action == "stop") {
                DeviceExtras.stopRing()
            } else {
                DeviceExtras.startRing(this)
                toast("PC is ringing your phone — tap Remote → Stop Ringing to stop.")
            }
        }
    }

    override fun onPanicLock(reason: String) {
        runOnUiThread {
            DeviceExtras.stopRing()
            store.isPrivacyLocked = true
            sessionManager.disconnect("Panic lock engaged: $reason")
            renderPrivacyLockOverlay()
            toast("Locked remotely by trusted PC.")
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
        runOnUiThread { renderSessionState() }
    }

    override fun onClipboardReceived(text: String, mime: String, fromName: String) {
        runOnUiThread {
            val session = sessionManager.currentSession
            val peerAllowed = session?.let { s ->
                store.getPairedPeers().firstOrNull { it.deviceId == s.peerDeviceId }?.clipboardSync ?: true
            } ?: false
            if (!store.clipboardSyncEnabled || !peerAllowed || store.isPrivacyLocked) {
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
            showLinkError(message)
            store.logAudit("link", "warning", "Link error", message)
            renderSessionState()
            renderAuditLog()
        }
    }
}
