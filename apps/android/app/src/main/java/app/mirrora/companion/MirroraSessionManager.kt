package app.mirrora.companion

import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.SocketTimeoutException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import javax.net.ssl.KeyManager
import javax.net.ssl.SSLSocket

/**
 * Manages a live, persistent, bidirectional MIRRORA Link v1 TLS 1.3 session.
 *
 * Handles:
 * - Initial QR URI pairing (`mirrora://pair?...`) or manual 6-digit pairing
 * - Post-pairing reconnection using pinned mutual TLS 1.3 (`hello` handshake)
 * - Background reader loop dispatching `hello`, `ping`/`pong`, `clipboard`, `clipboard_ack`, `disconnect`, `error`
 * - RTT latency measurements via `ping` / `pong`
 * - Clean thread-safe shutdown
 */
class MirroraSessionManager(
    private val listener: Listener,
) {
    data class SessionInfo(
        val peerDeviceId: String,
        val peerName: String,
        val peerPlatform: String,
        val peerFingerprint: String,
        val host: String,
        val port: Int,
        val connectedAtMs: Long,
        @Volatile var lastRttMs: Long? = null,
    )

    interface Listener {
        fun onStatusMessage(message: String)
        fun onPaired(peer: SessionInfo)
        fun onConnected(session: SessionInfo)
        fun onDisconnected(reason: String)
        fun onLatencyMeasured(rttMs: Long)
        fun onClipboardReceived(text: String, mime: String, fromName: String)
        fun onClipboardAck(ok: Boolean, error: String?)
        fun onRingRequested(action: String) {}
        fun onPanicLock(reason: String) {}
        fun onError(message: String)
    }

    private val ioExecutor: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "mirrora-link-io").apply { isDaemon = true }
    }
    private val writeExecutor: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "mirrora-link-tx").apply { isDaemon = true }
    }

    private val active = AtomicBoolean(false)
    private val nonceCounter = AtomicLong(1L)
    private val pendingPings = ConcurrentHashMap<Long, Long>()

    @Volatile
    private var socket: SSLSocket? = null

    @Volatile
    private var output: DataOutputStream? = null

    @Volatile
    var currentSession: SessionInfo? = null
        private set

    fun isConnected(): Boolean = active.get() && currentSession != null

    /**
     * Pairs via a `mirrora://pair` QR URI or manual 6-digit code and keeps the TLS 1.3 session open.
     */
    fun pairAndConnect(
        host: String,
        port: Int,
        code: String,
        token: String?,
        expectedServerFingerprint: String?,
        expectedServerDeviceId: String?,
        localDeviceId: String,
        localDeviceName: String,
        localFingerprintHex: String,
        keyManagers: Array<KeyManager>,
    ) {
        disconnectInternal(sendFrame = false, reason = "Starting new pairing.")
        ioExecutor.execute {
            try {
                val cleanHost = LinkProtocol.validateHost(host)
                val readTimeout = if (token == null) {
                    MirroraLinkClient.MANUAL_PAIR_READ_TIMEOUT_MS
                } else {
                    15_000
                }
                listener.onStatusMessage("Connecting to $cleanHost:$port over mutual TLS 1.3...")
                val sslSocket = if (expectedServerFingerprint != null) {
                    MirroraLinkClient.connectPinnedTls13(
                        cleanHost,
                        port,
                        expectedServerFingerprint,
                        keyManagers,
                        readTimeoutMs = readTimeout,
                    )
                } else {
                    MirroraLinkClient.connectPairingTls13(
                        cleanHost,
                        port,
                        keyManagers,
                        readTimeoutMs = readTimeout,
                    )
                }

                val peerFp = MirroraLinkClient.peerFingerprintHex(sslSocket)
                    ?: throw IllegalStateException("Server did not present a TLS certificate.")
                if (peerFp == localFingerprintHex.lowercase()) {
                    sslSocket.close()
                    throw SecurityException("Self-pairing is not allowed.")
                }
                if (expectedServerFingerprint != null && peerFp != expectedServerFingerprint.lowercase()) {
                    sslSocket.close()
                    throw SecurityException("Server certificate fingerprint does not match pairing URI.")
                }

                val out = DataOutputStream(sslSocket.outputStream)
                val input = DataInputStream(sslSocket.inputStream)

                val req = LinkProtocol.pairRequestFrame(
                    code = code,
                    token = token,
                    deviceId = localDeviceId,
                    deviceName = localDeviceName,
                    expectedServerFingerprint = expectedServerFingerprint,
                )
                LinkProtocol.writeFrame(out, req)
                if (token == null) {
                    listener.onStatusMessage("Waiting for approval on PC (verify the fingerprint shown on Windows)...")
                }

                val replyJson = LinkProtocol.readFrame(input)
                val reply = LinkProtocol.parseIncomingMessage(replyJson)
                if (reply is LinkProtocol.IncomingMessage.Error) {
                    sslSocket.close()
                    listener.onError("${reply.code}: ${reply.message}")
                    return@execute
                }
                if (reply !is LinkProtocol.IncomingMessage.PairResponse) {
                    sslSocket.close()
                    listener.onError("Unexpected response from server during pairing.")
                    return@execute
                }
                if (!reply.ok) {
                    sslSocket.close()
                    listener.onError(reply.error ?: "Pairing was rejected by the desktop app.")
                    return@execute
                }
                if (reply.fingerprint == null || reply.fingerprint != peerFp) {
                    sslSocket.close()
                    listener.onError("Server fingerprint mismatch in pairing response.")
                    return@execute
                }
                val peerDeviceId = LinkProtocol.validatePeerText(reply.deviceId, 128)
                    ?: run {
                        sslSocket.close()
                        listener.onError("Server returned an invalid device ID.")
                        return@execute
                    }
                if (expectedServerDeviceId != null && peerDeviceId != expectedServerDeviceId) {
                    sslSocket.close()
                    listener.onError("Paired device identity does not match the QR code.")
                    return@execute
                }

                val info = SessionInfo(
                    peerDeviceId = peerDeviceId,
                    peerName = LinkProtocol.validatePeerText(reply.name, 64) ?: "MIRRORA PC",
                    peerPlatform = LinkProtocol.validatePeerText(reply.platform, 32) ?: "windows",
                    peerFingerprint = peerFp,
                    host = cleanHost,
                    port = port,
                    connectedAtMs = System.currentTimeMillis(),
                )

                // Complete client greeting inside the encrypted channel (matching desktop role="client").
                LinkProtocol.writeFrame(
                    out,
                    LinkProtocol.helloFrame(localDeviceId, localDeviceName, localFingerprintHex),
                )

                listener.onPaired(info)
                activateAndReadLoop(sslSocket, out, input, info)
            } catch (e: Exception) {
                active.set(false)
                currentSession = null
                listener.onError("Pairing failed: ${e.message ?: e.javaClass.simpleName}")
            }
        }
    }

    /**
     * Reconnects to a previously paired desktop peer using exact SHA-256 certificate pinning
     * and the `hello` protocol handshake.
     */
    fun connectPinned(
        peer: LocalStore.PairedPeer,
        localDeviceId: String,
        localDeviceName: String,
        localFingerprintHex: String,
        keyManagers: Array<KeyManager>,
    ) {
        disconnectInternal(sendFrame = false, reason = "Reconnecting.")
        ioExecutor.execute {
            try {
                listener.onStatusMessage("Reconnecting to ${peer.name} (${peer.host}:${peer.port})...")
                val sslSocket = MirroraLinkClient.connectPinnedTls13(
                    peer.host,
                    peer.port,
                    peer.fingerprint,
                    keyManagers,
                )
                val out = DataOutputStream(sslSocket.outputStream)
                val input = DataInputStream(sslSocket.inputStream)

                LinkProtocol.writeFrame(
                    out,
                    LinkProtocol.helloFrame(localDeviceId, localDeviceName, localFingerprintHex),
                )

                val first = LinkProtocol.parseIncomingMessage(LinkProtocol.readFrame(input))
                when (first) {
                    is LinkProtocol.IncomingMessage.Hello -> {
                        if (first.protocol != LinkProtocol.PROTOCOL_VERSION) {
                            sslSocket.close()
                            listener.onError("Unsupported protocol version from ${peer.name}.")
                            return@execute
                        }
                        if (first.fingerprint != peer.fingerprint.lowercase()) {
                            sslSocket.close()
                            listener.onError("Peer certificate fingerprint mismatch.")
                            return@execute
                        }
                        val info = SessionInfo(
                            peerDeviceId = peer.deviceId,
                            peerName = LinkProtocol.validatePeerText(first.name, 64) ?: peer.name,
                            peerPlatform = LinkProtocol.validatePeerText(first.platform, 32) ?: peer.platform,
                            peerFingerprint = peer.fingerprint.lowercase(),
                            host = peer.host,
                            port = peer.port,
                            connectedAtMs = System.currentTimeMillis(),
                        )
                        activateAndReadLoop(sslSocket, out, input, info)
                    }
                    is LinkProtocol.IncomingMessage.Error -> {
                        sslSocket.close()
                        listener.onError("${first.message}")
                    }
                    else -> {
                        sslSocket.close()
                        listener.onError("Unexpected handshake response from ${peer.name}.")
                    }
                }
            } catch (e: Exception) {
                active.set(false)
                currentSession = null
                listener.onError("Reconnect failed: ${e.message ?: e.javaClass.simpleName}")
            }
        }
    }

    private fun activateAndReadLoop(
        sslSocket: SSLSocket,
        out: DataOutputStream,
        input: DataInputStream,
        info: SessionInfo,
    ) {
        socket = sslSocket
        output = out
        currentSession = info
        active.set(true)
        MirroraLinkClient.setSessionReadTimeout(sslSocket)
        listener.onConnected(info)

        // Immediately send a ping to display live RTT.
        sendPing()

        var disconnectReason = "Session closed."
        try {
            while (active.get()) {
                val frame = try {
                    LinkProtocol.readFrame(input)
                } catch (_: SocketTimeoutException) {
                    // Send keepalive ping when idle and keep reading.
                    if (active.get()) sendPing()
                    continue
                }
                when (val msg = LinkProtocol.parseIncomingMessage(frame)) {
                    is LinkProtocol.IncomingMessage.Ping -> {
                        enqueueFrame(LinkProtocol.pongFrame(msg.nonce))
                    }
                    is LinkProtocol.IncomingMessage.Pong -> {
                        val startedAt = pendingPings.remove(msg.nonce)
                        if (startedAt != null) {
                            val rtt = (System.nanoTime() - startedAt) / 1_000_000L
                            info.lastRttMs = rtt.coerceAtLeast(0L)
                            listener.onLatencyMeasured(info.lastRttMs ?: 0L)
                        }
                    }
                    is LinkProtocol.IncomingMessage.Clipboard -> {
                        listener.onClipboardReceived(msg.text, msg.mime, info.peerName)
                    }
                    is LinkProtocol.IncomingMessage.ClipboardAck -> {
                        listener.onClipboardAck(msg.ok, msg.error)
                    }
                    is LinkProtocol.IncomingMessage.Disconnect -> {
                        disconnectReason = msg.reason.ifBlank { "Peer disconnected." }
                        break
                    }
                    is LinkProtocol.IncomingMessage.Error -> {
                        disconnectReason = "${msg.code}: ${msg.message}"
                        break
                    }
                    is LinkProtocol.IncomingMessage.RingRequest -> {
                        listener.onRingRequested(msg.action)
                    }
                    is LinkProtocol.IncomingMessage.PanicLock -> {
                        listener.onPanicLock(msg.reason)
                    }
                    is LinkProtocol.IncomingMessage.Hello,
                    is LinkProtocol.IncomingMessage.PairResponse,
                    is LinkProtocol.IncomingMessage.Unknown -> {
                        // Ignore duplicate hello / ack / unknown frames safely.
                    }
                    else -> {
                        // Extended M3-M7 frames handled by dedicated modules.
                    }
                }
            }
        } catch (e: Exception) {
            if (active.get()) {
                disconnectReason = "Connection lost: ${e.message ?: "closed"}"
            }
        } finally {
            active.set(false)
            currentSession = null
            output = null
            pendingPings.clear()
            try {
                sslSocket.close()
            } catch (_: Exception) {
            }
            socket = null
            listener.onDisconnected(disconnectReason)
        }
    }

    fun sendPing() {
        if (!active.get()) return
        val nonce = nonceCounter.getAndIncrement()
        pendingPings[nonce] = System.nanoTime()
        enqueueFrame(LinkProtocol.pingFrame(nonce))
    }

    fun sendClipboard(text: String, mime: String = "text/plain"): Boolean {
        if (!active.get()) return false
        val frame = LinkProtocol.clipboardFrame(text, mime)
        enqueueFrame(frame)
        return true
    }

    fun sendClipboardAck(ok: Boolean, error: String? = null) {
        if (!active.get()) return
        enqueueFrame(LinkProtocol.clipboardAckFrame(ok, error))
    }

    fun sendRawFrame(frame: JSONObject): Boolean {
        if (!active.get()) return false
        enqueueFrame(frame)
        return true
    }

    private fun enqueueFrame(frame: JSONObject) {
        val out = output ?: return
        writeExecutor.execute {
            try {
                synchronized(out) {
                    LinkProtocol.writeFrame(out, frame)
                }
            } catch (_: Exception) {
                // Read loop handles disconnect cleanup.
            }
        }
    }

    fun disconnect(reason: String = "Closed on Android companion.") {
        disconnectInternal(sendFrame = true, reason = reason)
    }

    private fun disconnectInternal(sendFrame: Boolean, reason: String) {
        val wasActive = active.getAndSet(false)
        val out = output
        val sock = socket
        currentSession = null
        output = null
        socket = null
        pendingPings.clear()
        if (wasActive && sendFrame && out != null) {
            writeExecutor.execute {
                try {
                    synchronized(out) {
                        LinkProtocol.writeFrame(out, LinkProtocol.disconnectFrame(reason))
                    }
                } catch (_: Exception) {
                } finally {
                    try {
                        sock?.close()
                    } catch (_: Exception) {
                    }
                }
            }
        } else if (sock != null) {
            // Never close a Conscrypt SSLSocket on the main thread while the reader thread
            // may hold the SSLInputStream monitor lock.
            writeExecutor.execute {
                try {
                    sock.close()
                } catch (_: Exception) {
                }
            }
        }
    }

    fun shutdown() {
        disconnectInternal(sendFrame = true, reason = "App closed.")
        ioExecutor.shutdownNow()
        writeExecutor.shutdownNow()
    }
}
