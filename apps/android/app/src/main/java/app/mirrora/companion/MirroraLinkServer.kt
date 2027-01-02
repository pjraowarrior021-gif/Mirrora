package app.mirrora.companion

import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.InetSocketAddress
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import javax.net.ssl.KeyManager
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLServerSocket
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager

/**
 * Opt-in incoming MIRRORA Link TLS 1.3 server for Android (enables phone-to-phone and
 * PC-initiated connections with the same explicit fingerprint approval gate as desktop).
 */
class MirroraLinkServer(
    private val keyManagers: Array<KeyManager>,
    private val localDeviceId: String,
    private val localDeviceName: String,
    private val localFingerprintHex: String,
    private val trustedFingerprints: () -> Set<String>,
    private val onApprovePairing: (peerName: String, peerFingerprint: String, code: String) -> Boolean,
    private val onIncomingClipboard: (fromName: String, text: String) -> Unit,
    private val onPanicLock: (fromName: String) -> Unit,
) {
    private val running = AtomicBoolean(false)
    private val lastPairByIp = ConcurrentHashMap<String, Long>()
    private val lastPairGlobal = AtomicLong(0L)

    @Volatile
    private var serverSocket: SSLServerSocket? = null

    fun start(port: Int = LinkProtocol.LINK_PORT) {
        if (!running.compareAndSet(false, true)) return
        Thread({
            try {
                val tm = object : X509TrustManager {
                    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
                        if (chain.isEmpty()) throw CertificateException("Client presented no certificate.")
                    }

                    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
                        throw CertificateException("Not used on server.")
                    }

                    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
                }
                val ctx = SSLContext.getInstance("TLSv1.3")
                ctx.init(keyManagers, arrayOf<TrustManager>(tm), SecureRandom())
                val ss = ctx.serverSocketFactory.createServerSocket() as SSLServerSocket
                ss.enabledProtocols = arrayOf("TLSv1.3")
                ss.needClientAuth = true
                ss.reuseAddress = true
                ss.bind(InetSocketAddress(port))
                serverSocket = ss

                while (running.get()) {
                    val client = ss.accept() as SSLSocket
                    val remoteAddr = client.inetAddress
                    if (remoteAddr == null || !LinkProtocol.isLocalIp(remoteAddr)) {
                        client.close()
                        continue
                    }
                    Thread({ handleClient(client) }, "mirrora-android-srv-client").apply {
                        isDaemon = true
                        start()
                    }
                }
            } catch (_: Exception) {
                // Socket closed cleanly on stop().
            } finally {
                running.set(false)
            }
        }, "mirrora-android-link-srv").apply {
            isDaemon = true
            start()
        }
    }

    fun stop() {
        running.set(false)
        try {
            serverSocket?.close()
        } catch (_: Exception) {
        }
        serverSocket = null
    }

    private fun handleClient(socket: SSLSocket) {
        socket.use {
            socket.soTimeout = 30_000
            socket.startHandshake()
            val peerFp = MirroraLinkClient.peerFingerprintHex(socket) ?: return
            val remoteIp = socket.inetAddress?.hostAddress ?: "unknown"
            val trusted = isTrustedFingerprint(peerFp, trustedFingerprints())
            val input = DataInputStream(socket.inputStream)
            val output = DataOutputStream(socket.outputStream)

            val first = LinkProtocol.parseIncomingMessage(LinkProtocol.readFrame(input))
            val peerName: String = when (first) {
                is LinkProtocol.IncomingMessage.PairRequest -> {
                    if (!allowPairRequest(remoteIp)) {
                        LinkProtocol.writeFrame(
                            output,
                            JSONObject().apply {
                                put("type", "pair_response")
                                put("ok", false)
                                put("error", "Too many pairing requests. Wait a moment and try again.")
                            },
                        )
                        return
                    }
                    val expectedFp = first.expectedServerFingerprint
                    if (expectedFp != null && !LinkProtocol.constantTimeEquals(
                            expectedFp.lowercase(Locale.US).toByteArray(Charsets.US_ASCII),
                            localFingerprintHex.lowercase(Locale.US).toByteArray(Charsets.US_ASCII),
                        )
                    ) {
                        LinkProtocol.writeFrame(
                            output,
                            JSONObject().apply {
                                put("type", "pair_response")
                                put("ok", false)
                                put("error", "Server certificate does not match pairing payload.")
                            },
                        )
                        return
                    }
                    val ok = onApprovePairing(first.name, peerFp, first.code)
                    val reply = JSONObject().apply {
                        put("type", "pair_response")
                        put("ok", ok)
                        if (ok) {
                            put("error", JSONObject.NULL)
                            put("device_id", localDeviceId)
                            put("name", localDeviceName)
                            put("platform", "android")
                            put("fingerprint", localFingerprintHex)
                            put("capabilities", org.json.JSONArray(LinkProtocol.ANDROID_CAPABILITIES))
                        } else {
                            put("error", "Pairing rejected on Android device.")
                        }
                    }
                    LinkProtocol.writeFrame(output, reply)
                    if (!ok) return
                    first.name
                }
                is LinkProtocol.IncomingMessage.Hello -> {
                    if (!trusted) {
                        LinkProtocol.writeFrame(
                            output,
                            JSONObject().put("type", "error").put("code", "untrusted").put("message", "Device is not paired."),
                        )
                        return
                    }
                    LinkProtocol.writeFrame(output, LinkProtocol.helloFrame(localDeviceId, localDeviceName, localFingerprintHex))
                    first.name
                }
                else -> return
            }

            while (running.get()) {
                val msg = LinkProtocol.parseIncomingMessage(LinkProtocol.readFrame(input))
                when (msg) {
                    is LinkProtocol.IncomingMessage.Ping -> LinkProtocol.writeFrame(output, LinkProtocol.pongFrame(msg.nonce))
                    is LinkProtocol.IncomingMessage.Clipboard -> {
                        onIncomingClipboard(peerName, msg.text)
                        LinkProtocol.writeFrame(output, LinkProtocol.clipboardAckFrame(true))
                    }
                    is LinkProtocol.IncomingMessage.PanicLock -> {
                        // One-way lock only from a trusted pinned peer.
                        onPanicLock(peerName)
                    }
                    is LinkProtocol.IncomingMessage.Disconnect -> break
                    else -> {}
                }
            }
        }
    }

    private fun allowPairRequest(remoteIp: String, nowMs: Long = System.currentTimeMillis()): Boolean {
        return checkPairRateLimit(remoteIp, nowMs, lastPairByIp, lastPairGlobal)
    }

    companion object {
        internal const val PAIR_IP_COOLDOWN_MS = 10_000L
        internal const val PAIR_GLOBAL_COOLDOWN_MS = 3_000L
        private const val MAX_TRACKED_IPS = 64

        internal fun isTrustedFingerprint(peerFingerprint: String, trusted: Set<String>): Boolean {
            if (trusted.isEmpty()) return false
            val target = peerFingerprint.lowercase(Locale.US).toByteArray(Charsets.US_ASCII)
            var matched = false
            for (fp in trusted) {
                val candidate = fp.lowercase(Locale.US).toByteArray(Charsets.US_ASCII)
                if (LinkProtocol.constantTimeEquals(target, candidate)) {
                    matched = true
                }
            }
            return matched
        }

        internal fun checkPairRateLimit(
            remoteIp: String,
            nowMs: Long,
            lastByIp: ConcurrentHashMap<String, Long>,
            lastGlobal: AtomicLong,
        ): Boolean {
            synchronized(lastByIp) {
                val prevGlobal = lastGlobal.get()
                if (prevGlobal != 0L && nowMs - prevGlobal < PAIR_GLOBAL_COOLDOWN_MS) {
                    return false
                }
                val prevIp = lastByIp[remoteIp]
                if (prevIp != null && nowMs - prevIp < PAIR_IP_COOLDOWN_MS) {
                    return false
                }
                if (lastByIp.size >= MAX_TRACKED_IPS) {
                    val cutoff = nowMs - PAIR_IP_COOLDOWN_MS
                    lastByIp.entries.removeIf { it.value < cutoff }
                    if (lastByIp.size >= MAX_TRACKED_IPS) {
                        lastByIp.clear()
                    }
                }
                lastByIp[remoteIp] = nowMs
                lastGlobal.set(nowMs)
                return true
            }
        }
    }
}
