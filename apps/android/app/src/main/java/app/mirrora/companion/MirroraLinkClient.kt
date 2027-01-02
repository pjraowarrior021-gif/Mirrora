package app.mirrora.companion

import android.os.Build
import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Locale
import javax.net.ssl.KeyManager
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager

/**
 * Mutual-auth TLS 1.3 client and LAN discovery probe for MIRRORA Link v1.
 *
 * Security invariants:
 * - Only connects to loopback, RFC1918 private LAN, link-local, or ULA addresses (checked post-DNS).
 * - TLS 1.3 only, ALPN `mirrora-link/1`.
 * - Presents the device's Android Keystore ECDSA P-256 client certificate (required by desktop).
 * - Pins the server's leaf X.509 certificate SHA-256 fingerprint using constant-time comparison.
 */
object MirroraLinkClient {
    const val PROTOCOL_VERSION = LinkProtocol.PROTOCOL_VERSION
    const val MAX_FRAME_BYTES = LinkProtocol.MAX_FRAME_BYTES
    const val MAX_CLIPBOARD_BYTES = LinkProtocol.MAX_CLIPBOARD_BYTES

    private const val CONNECT_TIMEOUT_MS = 10_000
    private const val READ_TIMEOUT_MS = 15_000
    const val MANUAL_PAIR_READ_TIMEOUT_MS = 70_000
    private const val SESSION_READ_TIMEOUT_MS = 60_000

    /**
     * Resolves [host] and refuses to proceed if any resolved address is a public/routable IP.
     */
    fun resolveAndVerifyLocalAddress(host: String): InetAddress {
        val clean = LinkProtocol.validateHost(host)
        val addresses = InetAddress.getAllByName(clean)
        if (addresses.isEmpty()) {
            throw IOException("No network address found for $clean.")
        }
        val local = addresses.firstOrNull { LinkProtocol.isLocalIp(it) }
            ?: throw SecurityException("Blocked non-local address: MIRRORA Link only connects on your local Wi-Fi network.")
        return local
    }

    /**
     * Opens a mutual-auth TLS 1.3 socket pinned to [expectedFingerprintHex].
     */
    fun connectPinnedTls13(
        host: String,
        port: Int,
        expectedFingerprintHex: String,
        keyManagers: Array<KeyManager>?,
        readTimeoutMs: Int = READ_TIMEOUT_MS,
    ): SSLSocket {
        val normalized = LinkProtocol.normalizeFingerprint(expectedFingerprintHex)
            ?: throw IllegalArgumentException("Pinned fingerprint must be 64 hex characters.")
        return openTls13Socket(host, port, normalized, keyManagers, readTimeoutMs)
    }

    /**
     * Opens a mutual-auth TLS 1.3 socket in pairing mode (only for manual 6-digit code entry
     * without a QR fingerprint). The desktop server STILL requires the 6-digit code AND explicit
     * host-side fingerprint confirmation before accepting the pairing.
     */
    fun connectPairingTls13(
        host: String,
        port: Int,
        keyManagers: Array<KeyManager>?,
        readTimeoutMs: Int = READ_TIMEOUT_MS,
    ): SSLSocket {
        return openTls13Socket(host, port, null, keyManagers, readTimeoutMs)
    }

    private fun openTls13Socket(
        host: String,
        port: Int,
        expectedFingerprintHex: String?,
        keyManagers: Array<KeyManager>?,
        readTimeoutMs: Int,
    ): SSLSocket {
        if (port !in 1..65535) throw IllegalArgumentException("Port must be between 1 and 65535.")
        val targetAddr = resolveAndVerifyLocalAddress(host)

        val pinManager = object : X509TrustManager {
            override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
                throw CertificateException("Client verification is not supported on Android client.")
            }

            override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
                val leaf = chain.firstOrNull()
                    ?: throw CertificateException("Server presented no certificate.")
                if (expectedFingerprintHex != null) {
                    val actual = LinkProtocol.sha256Hex(leaf.encoded)
                    if (!LinkProtocol.constantTimeEquals(
                            actual.toByteArray(Charsets.US_ASCII),
                            expectedFingerprintHex.lowercase(Locale.US).toByteArray(Charsets.US_ASCII),
                        )
                    ) {
                        throw CertificateException("Server certificate fingerprint mismatch.")
                    }
                }
            }

            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
        }

        val ctx = SSLContext.getInstance("TLSv1.3")
        ctx.init(keyManagers, arrayOf<TrustManager>(pinManager), SecureRandom())
        val socket = ctx.socketFactory.createSocket() as SSLSocket
        socket.enabledProtocols = arrayOf("TLSv1.3")
        socket.tcpNoDelay = true
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val params = socket.sslParameters
            params.applicationProtocols = arrayOf(LinkProtocol.LINK_ALPN)
            socket.sslParameters = params
        }
        socket.soTimeout = readTimeoutMs
        socket.connect(InetSocketAddress(targetAddr, port), CONNECT_TIMEOUT_MS)
        socket.startHandshake()
        return socket
    }

    /**
     * Extracts the leaf server certificate SHA-256 hex fingerprint from an established TLS socket.
     */
    fun peerFingerprintHex(socket: SSLSocket): String? {
        val cert = socket.session.peerCertificates.firstOrNull() ?: return null
        return LinkProtocol.sha256Hex(cert.encoded)
    }

    fun setSessionReadTimeout(socket: SSLSocket, timeoutMs: Int = SESSION_READ_TIMEOUT_MS) {
        socket.soTimeout = timeoutMs
    }

    /**
     * Broadcasts a UDP `MIRRORA_DISCOVER_V1` probe on the local network and returns discovered peers.
     * Discovery never grants trust: peers must still be paired with a code or QR URI.
     */
    fun discoverPeers(
        port: Int = LinkProtocol.DISCOVERY_PORT,
        timeoutMs: Int = 1400,
        excludeDeviceId: String? = null,
    ): List<LinkProtocol.DiscoveredPeer> {
        val peers = LinkedHashMap<String, LinkProtocol.DiscoveredPeer>()
        val probe = LinkProtocol.DISCOVERY_MAGIC.toByteArray(Charsets.UTF_8)
        DatagramSocket().use { socket ->
            socket.broadcast = true
            socket.soTimeout = 250
            val targets = listOf(
                InetAddress.getByName("255.255.255.255"),
                InetAddress.getByName("127.0.0.1"),
            )
            for (target in targets) {
                try {
                    socket.send(DatagramPacket(probe, probe.size, target, port))
                } catch (_: Exception) {
                    // Continue if one interface/target is unreachable.
                }
            }

            val deadline = System.currentTimeMillis() + timeoutMs
            val buf = ByteArray(2048)
            while (System.currentTimeMillis() < deadline) {
                try {
                    val packet = DatagramPacket(buf, buf.size)
                    socket.receive(packet)
                    val srcAddr = packet.address ?: continue
                    if (!LinkProtocol.isLocalIp(srcAddr)) continue
                    val jsonText = String(packet.data, packet.offset, packet.length, Charsets.UTF_8)
                    val peer = LinkProtocol.parseDiscoveryBeacon(jsonText, srcAddr.hostAddress.orEmpty()) ?: continue
                    if (excludeDeviceId != null && peer.deviceId == excludeDeviceId) continue
                    val existing = peers[peer.deviceId]
                    if (existing == null || (existing.address == "127.0.0.1" && peer.address != "127.0.0.1")) {
                        peers[peer.deviceId] = peer
                    }
                } catch (_: java.net.SocketTimeoutException) {
                    // Keep listening until deadline.
                } catch (_: Exception) {
                    break
                }
            }
        }
        return peers.values.sortedBy { it.name.lowercase(Locale.US) }
    }

    // Backwards-compatible delegates to LinkProtocol
    fun parsePairingUri(raw: String): LinkProtocol.PairingPayload = LinkProtocol.parsePairingUri(raw)
    fun writeFrame(out: DataOutputStream, message: JSONObject) = LinkProtocol.writeFrame(out, message)
    fun readFrame(input: DataInputStream): JSONObject = LinkProtocol.readFrame(input)
    fun pairRequestFrame(payload: LinkProtocol.PairingPayload, deviceId: String, deviceName: String): JSONObject =
        LinkProtocol.pairRequestFrame(payload, deviceId, deviceName)
    fun clipboardFrame(text: String, mime: String = "text/plain"): JSONObject = LinkProtocol.clipboardFrame(text, mime)
}
