package app.mirrora.companion

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

/**
 * Connected-device foreground service that keeps the pinned mutual TLS 1.3 MIRRORA Link
 * session alive in the background (screen off / HyperOS), sends periodic keepalive pings,
 * and automatically reconnects with exponential backoff when Wi-Fi drops or the PC wakes up.
 */
class MirroraLinkService : Service() {

    private val handler = Handler(Looper.getMainLooper())
    private var connectivityManager: ConnectivityManager? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private var keepAliveRunning = false
    private val keepAliveRunnable = object : Runnable {
        override fun run() {
            if (!keepAliveRunning) return
            val mgr = MirroraLinkRuntime.sessionManager
            val store = MirroraLinkRuntime.store
            if (mgr != null && mgr.isConnected()) {
                mgr.sendPing()
            }
            val delayMs = if (store?.lowResourceMode == true) 45_000L else 25_000L
            handler.postDelayed(this, delayMs)
        }
    }

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
        registerWifiCallback()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_DISCONNECT -> {
                MirroraLinkRuntime.manualDisconnect("Disconnected from notification.")
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_UPDATE -> {
                val title = intent.getStringExtra(EXTRA_TITLE) ?: "MIRRORA Link"
                val text = intent.getStringExtra(EXTRA_TEXT) ?: "Monitoring connection"
                updateNotification(title, text)
            }
            ACTION_STOP -> {
                keepAliveRunning = false
                handler.removeCallbacks(keepAliveRunnable)
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                return START_NOT_STICKY
            }
            else -> {
                val title = intent?.getStringExtra(EXTRA_TITLE) ?: "MIRRORA Link"
                val text = intent?.getStringExtra(EXTRA_TEXT) ?: "Keeping connection alive"
                startForegroundCompat(buildNotification(title, text))
                if (!keepAliveRunning) {
                    keepAliveRunning = true
                    handler.postDelayed(keepAliveRunnable, 20_000L)
                }
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        keepAliveRunning = false
        handler.removeCallbacks(keepAliveRunnable)
        unregisterWifiCallback()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun startForegroundCompat(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun updateNotification(title: String, text: String) {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        nm.notify(NOTIFICATION_ID, buildNotification(title, text))
    }

    private fun buildNotification(title: String, text: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val disconnectIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, MirroraLinkService::class.java).apply { action = ACTION_DISCONNECT },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_mirrora)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setContentIntent(openIntent)
            .addAction(0, "Disconnect", disconnectIntent)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .build()
    }

    private fun createNotificationChannel() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        val existing = nm.getNotificationChannel(CHANNEL_ID)
        if (existing != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "MIRRORA Link Connection",
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = "Keeps your encrypted TLS 1.3 PC connection active when the screen is off."
            setShowBadge(false)
        }
        nm.createNotificationChannel(channel)
    }

    private fun registerWifiCallback() {
        val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
        connectivityManager = cm
        val req = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .build()
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                MirroraLinkRuntime.onWifiAvailable()
            }

            override fun onLost(network: Network) {
                MirroraLinkRuntime.onWifiLost()
            }
        }
        networkCallback = cb
        try {
            cm.registerNetworkCallback(req, cb)
        } catch (_: Exception) {
        }
    }

    private fun unregisterWifiCallback() {
        val cb = networkCallback ?: return
        try {
            connectivityManager?.unregisterNetworkCallback(cb)
        } catch (_: Exception) {
        }
        networkCallback = null
    }

    companion object {
        const val CHANNEL_ID = "mirrora_link_keepalive"
        const val NOTIFICATION_ID = 45823
        const val ACTION_START = "app.mirrora.companion.ACTION_START"
        const val ACTION_UPDATE = "app.mirrora.companion.ACTION_UPDATE"
        const val ACTION_STOP = "app.mirrora.companion.ACTION_STOP"
        const val ACTION_DISCONNECT = "app.mirrora.companion.ACTION_DISCONNECT"
        const val EXTRA_TITLE = "title"
        const val EXTRA_TEXT = "text"

        fun startOrUpdate(context: Context, title: String, text: String, startForeground: Boolean) {
            try {
                val intent = Intent(context, MirroraLinkService::class.java).apply {
                    action = if (startForeground) ACTION_START else ACTION_UPDATE
                    putExtra(EXTRA_TITLE, title)
                    putExtra(EXTRA_TEXT, text)
                }
                if (startForeground) {
                    ContextCompat.startForegroundService(context, intent)
                } else {
                    context.startService(intent)
                }
            } catch (_: Exception) {
            }
        }

        fun stop(context: Context) {
            try {
                context.startService(
                    Intent(context, MirroraLinkService::class.java).apply { action = ACTION_STOP },
                )
            } catch (_: Exception) {
            }
        }
    }
}

/**
 * Process-scoped runtime holder so the active TLS 1.3 session, keepalive service, and
 * exponential-backoff auto-reconnect survive Activity rotation/backgrounding.
 */
object MirroraLinkRuntime {
    @Volatile var store: LocalStore? = null
    @Volatile var identity: MirroraKeyStore.DeviceIdentityHandle? = null
    @Volatile var sessionManager: MirroraSessionManager? = null
    @Volatile var lastTargetPeer: LocalStore.PairedPeer? = null
    @Volatile var lastTargetHost: String? = null
    @Volatile var lastTargetPort: Int = LinkProtocol.LINK_PORT

    private val handler = Handler(Looper.getMainLooper())
    private var manuallyDisconnected = false
    private var reconnectAttempt = 0
    private var reconnectScheduled = false
    private var appContext: Context? = null
    private var uiListener: MirroraSessionManager.Listener? = null

    private val reconnectRunnable = Runnable {
        reconnectScheduled = false
        val ctx = appContext ?: return@Runnable
        val st = store ?: return@Runnable
        val id = identity ?: return@Runnable
        val mgr = sessionManager ?: return@Runnable
        if (manuallyDisconnected || st.isPrivacyLocked || !st.autoReconnectEnabled || mgr.isConnected()) {
            return@Runnable
        }
        val peer = lastTargetPeer ?: st.getPairedPeers().firstOrNull { it.autoReconnect } ?: return@Runnable
        lastTargetPeer = peer
        lastTargetHost = peer.host
        lastTargetPort = peer.port
        MirroraLinkService.startOrUpdate(
            ctx,
            "MIRRORA · Reconnecting",
            "Trying ${peer.displayName()} (${peer.host})",
            startForeground = st.keepAliveInBackground,
        )
        mgr.connectPinned(
            peer = peer,
            localDeviceId = st.getOrCreateDeviceId(),
            localDeviceName = st.getDeviceName(),
            localFingerprintHex = id.fingerprintHex,
            keyManagers = id.keyManagers,
        )
    }

    fun init(context: Context, localStore: LocalStore, deviceIdentity: MirroraKeyStore.DeviceIdentityHandle) {
        appContext = context.applicationContext
        store = localStore
        identity = deviceIdentity
        if (sessionManager == null) {
            sessionManager = MirroraSessionManager(dispatchListener)
        }
    }

    fun setUiListener(listener: MirroraSessionManager.Listener?) {
        uiListener = listener
    }

    fun markManualConnect(peer: LocalStore.PairedPeer) {
        manuallyDisconnected = false
        reconnectAttempt = 0
        cancelReconnect()
        lastTargetPeer = peer
        lastTargetHost = peer.host
        lastTargetPort = peer.port
        val ctx = appContext ?: return
        if (store?.keepAliveInBackground == true) {
            MirroraLinkService.startOrUpdate(ctx, "MIRRORA · Connecting", peer.displayName(), startForeground = true)
        }
    }

    fun markManualPairing(host: String, port: Int) {
        manuallyDisconnected = false
        reconnectAttempt = 0
        cancelReconnect()
        lastTargetHost = host
        lastTargetPort = port
    }

    fun manualDisconnect(reason: String) {
        manuallyDisconnected = true
        reconnectAttempt = 0
        cancelReconnect()
        sessionManager?.disconnect(reason)
        appContext?.let { MirroraLinkService.stop(it) }
    }

    fun onWifiAvailable() {
        val st = store ?: return
        if (manuallyDisconnected || st.isPrivacyLocked || !st.autoReconnectEnabled) return
        if (sessionManager?.isConnected() == true) return
        reconnectAttempt = 0
        scheduleReconnect(delayMs = 1_500L)
    }

    fun onWifiLost() {
        cancelReconnect()
        val ctx = appContext ?: return
        if (store?.keepAliveInBackground == true && !manuallyDisconnected) {
            MirroraLinkService.startOrUpdate(ctx, "MIRRORA · Waiting for Wi-Fi", "Reconnects automatically when Wi-Fi returns", startForeground = false)
        }
    }

    private fun scheduleReconnect(delayMs: Long? = null) {
        val st = store ?: return
        if (manuallyDisconnected || st.isPrivacyLocked || !st.autoReconnectEnabled) return
        val peer = lastTargetPeer ?: st.getPairedPeers().firstOrNull { it.autoReconnect } ?: return
        if (!peer.autoReconnect) return
        if (reconnectScheduled) return
        val backoff = delayMs ?: computeBackoffMs(reconnectAttempt)
        reconnectAttempt = (reconnectAttempt + 1).coerceAtMost(5)
        reconnectScheduled = true
        handler.postDelayed(reconnectRunnable, backoff)
    }

    private fun cancelReconnect() {
        handler.removeCallbacks(reconnectRunnable)
        reconnectScheduled = false
    }

    private fun computeBackoffMs(attempt: Int): Long {
        return when (attempt) {
            0 -> 2_000L
            1 -> 4_000L
            2 -> 8_000L
            3 -> 16_000L
            else -> 30_000L
        }
    }

    private val dispatchListener = object : MirroraSessionManager.Listener {
        override fun onStatusMessage(message: String) {
            uiListener?.onStatusMessage(message)
        }

        override fun onPaired(peer: MirroraSessionManager.SessionInfo) {
            val st = store
            val record = LocalStore.PairedPeer(
                deviceId = peer.peerDeviceId,
                name = peer.peerName,
                platform = peer.peerPlatform,
                fingerprint = peer.peerFingerprint,
                host = peer.host,
                port = peer.port,
                pairedAtMs = System.currentTimeMillis(),
                clipboardSync = st?.clipboardSyncEnabled ?: false,
                autoReconnect = true,
            )
            st?.savePairedPeer(record)
            lastTargetPeer = record
            lastTargetHost = record.host
            lastTargetPort = record.port
            manuallyDisconnected = false
            reconnectAttempt = 0
            st?.logAudit(
                "link",
                "info",
                "Paired with PC",
                "${peer.peerName} (${LinkProtocol.shortFingerprint(peer.peerFingerprint)}) pinned over TLS 1.3.",
            )
            uiListener?.onPaired(peer)
        }

        override fun onConnected(session: MirroraSessionManager.SessionInfo) {
            reconnectAttempt = 0
            cancelReconnect()
            lastTargetHost = session.host
            lastTargetPort = session.port
            store?.logAudit("link", "info", "Link connected", "Mutual TLS 1.3 session active with ${session.peerName}.")
            val ctx = appContext
            if (ctx != null && store?.keepAliveInBackground == true) {
                MirroraLinkService.startOrUpdate(
                    ctx,
                    "MIRRORA · Connected",
                    "${session.peerName} (${session.host})",
                    startForeground = true,
                )
            }
            uiListener?.onConnected(session)
        }

        override fun onDisconnected(reason: String) {
            val st = store
            val ctx = appContext
            if (!manuallyDisconnected && st?.isPrivacyLocked != true && st?.autoReconnectEnabled == true) {
                scheduleReconnect()
                if (ctx != null && st.keepAliveInBackground) {
                    MirroraLinkService.startOrUpdate(
                        ctx,
                        "MIRRORA · Reconnecting",
                        "Connection dropped; retrying automatically…",
                        startForeground = false,
                    )
                }
            } else if (ctx != null) {
                MirroraLinkService.stop(ctx)
            }
            uiListener?.onDisconnected(reason)
        }

        override fun onLatencyMeasured(rttMs: Long) {
            val ctx = appContext
            val s = sessionManager?.currentSession
            if (ctx != null && s != null && store?.keepAliveInBackground == true) {
                MirroraLinkService.startOrUpdate(
                    ctx,
                    "MIRRORA · Connected",
                    "${s.peerName} · ${rttMs} ms",
                    startForeground = false,
                )
            }
            uiListener?.onLatencyMeasured(rttMs)
        }

        override fun onClipboardReceived(text: String, mime: String, fromName: String) {
            uiListener?.onClipboardReceived(text, mime, fromName)
        }

        override fun onClipboardAck(ok: Boolean, error: String?) {
            uiListener?.onClipboardAck(ok, error)
        }

        override fun onRingRequested(action: String) {
            uiListener?.onRingRequested(action)
        }

        override fun onPanicLock(reason: String) {
            uiListener?.onPanicLock(reason)
        }

        override fun onError(message: String) {
            val st = store
            if (!manuallyDisconnected && st?.isPrivacyLocked != true && st?.autoReconnectEnabled == true) {
                val lower = message.lowercase()
                val retryable = !lower.contains("wrong") &&
                    !lower.contains("incorrect") &&
                    !lower.contains("expired") &&
                    !lower.contains("revoked") &&
                    !lower.contains("mismatch") &&
                    !lower.contains("no pairing window")
                if (retryable && lastTargetPeer != null) {
                    scheduleReconnect()
                }
            }
            uiListener?.onError(message)
        }
    }
}
