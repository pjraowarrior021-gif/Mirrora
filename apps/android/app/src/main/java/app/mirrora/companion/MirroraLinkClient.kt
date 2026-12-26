package app.mirrora.companion

import android.net.Uri
import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.InetSocketAddress
import java.security.MessageDigest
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
 * Minimal TLS 1.3 client implementing the MIRRORA Link v1 wire protocol
 * (4-byte big-endian length prefix + UTF-8 JSON frame, SHA-256 certificate pinning).
 *
 * Zero third-party dependencies: uses Android's built-in TLSv1.3 SSLContext and org.json.
 */
object MirroraLinkClient {
    const val PROTOCOL_VERSION = 1
    const val MAX_FRAME_BYTES = 256 * 1024
    const val MAX_CLIPBOARD_BYTES = 64 * 1024
    private const val CONNECT_TIMEOUT_MS = 12_000
    private const val READ_TIMEOUT_MS = 15_000

    data class PairingPayload(
        val version: Int,
        val host: String,
        val port: Int,
        val code: String,
        val token: String?,
        val expectedFingerprint: String,
        val deviceId: String,
        val name: String,
    )

    fun parsePairingUri(raw: String): PairingPayload {
        if (raw.length > 4096) throw IllegalArgumentException("Pairing URI is too long.")
        val uri = Uri.parse(raw.trim())
        if (uri.scheme != "mirrora" || uri.host != "pair") {
            throw IllegalArgumentException("Expected a mirrora://pair URI.")
        }
        val version = uri.getQueryParameter("v")?.toIntOrNull()
            ?: throw IllegalArgumentException("Missing pairing version.")
        if (version != PROTOCOL_VERSION) {
            throw IllegalArgumentException("Unsupported pairing version: $version")
        }
        val host = uri.getQueryParameter("host")?.takeIf { it.isNotBlank() }
            ?: throw IllegalArgumentException("Missing host.")
        val port = uri.getQueryParameter("port")?.toIntOrNull()?.takeIf { it in 1..65535 }
            ?: throw IllegalArgumentException("Invalid port.")
        val code = uri.getQueryParameter("code")
            ?.takeIf { it.length == 6 && it.all { ch -> ch.isDigit() } }
            ?: throw IllegalArgumentException("Pairing code must be six digits.")
        val fp = uri.getQueryParameter("fp")
            ?.lowercase(Locale.US)
            ?.takeIf { it.length == 64 && it.all { ch -> ch in '0'..'9' || ch in 'a'..'f' } }
            ?: throw IllegalArgumentException("Missing or invalid SHA-256 certificate fingerprint.")
        val deviceId = uri.getQueryParameter("device_id")?.takeIf { it.isNotBlank() }
            ?: throw IllegalArgumentException("Missing device_id.")
        val name = uri.getQueryParameter("name").orEmpty().ifBlank { "MIRRORA device" }
        val token = uri.getQueryParameter("token")
        return PairingPayload(version, host, port, code, token, fp, deviceId, name)
    }

    /**
     * Opens a TLS 1.3 socket pinned to the exact SHA-256 DER fingerprint of the peer certificate.
     * Pass [keyManagers] when presenting a client certificate for mutual TLS.
     */
    fun connectPinnedTls13(
        host: String,
        port: Int,
        expectedFingerprintHex: String,
        keyManagers: Array<KeyManager>? = null,
    ): SSLSocket {
        val normalized = expectedFingerprintHex.trim().lowercase(Locale.US)
        if (normalized.length != 64 || !normalized.all { it in '0'..'9' || it in 'a'..'f' }) {
            throw IllegalArgumentException("Pinned fingerprint must be 64 hex characters.")
        }

        val pinManager = object : X509TrustManager {
            override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
                throw CertificateException("Client verification is not supported on Android client.")
            }

            override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
                val leaf = chain.firstOrNull()
                    ?: throw CertificateException("Server presented no certificate.")
                val actual = sha256Hex(leaf.encoded)
                if (!constantTimeEquals(actual.toByteArray(Charsets.US_ASCII), normalized.toByteArray(Charsets.US_ASCII))) {
                    throw CertificateException("Server certificate fingerprint mismatch.")
                }
            }

            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
        }

        val ctx = SSLContext.getInstance("TLSv1.3")
        ctx.init(keyManagers, arrayOf<TrustManager>(pinManager), SecureRandom())
        val socket = ctx.socketFactory.createSocket() as SSLSocket
        socket.enabledProtocols = arrayOf("TLSv1.3")
        socket.soTimeout = READ_TIMEOUT_MS
        socket.connect(InetSocketAddress(host, port), CONNECT_TIMEOUT_MS)
        socket.startHandshake()
        return socket
    }

    fun writeFrame(out: DataOutputStream, message: JSONObject) {
        val payload = message.toString().toByteArray(Charsets.UTF_8)
        if (payload.isEmpty() || payload.size > MAX_FRAME_BYTES) {
            throw IOException("Frame size out of bounds: ${payload.size}")
        }
        out.writeInt(payload.size)
        out.write(payload)
        out.flush()
    }

    fun readFrame(input: DataInputStream): JSONObject {
        val len = input.readInt()
        if (len <= 0 || len > MAX_FRAME_BYTES) {
            throw IOException("Invalid incoming frame length: $len")
        }
        val buf = ByteArray(len)
        input.readFully(buf)
        return JSONObject(String(buf, Charsets.UTF_8))
    }

    fun pairRequestFrame(
        payload: PairingPayload,
        deviceId: String,
        deviceName: String,
    ): JSONObject = JSONObject().apply {
        put("type", "pair_request")
        put("code", payload.code)
        if (payload.token != null) put("token", payload.token) else put("token", JSONObject.NULL)
        put("device_id", deviceId)
        put("name", deviceName)
        put("platform", "android")
        put("expected_server_fingerprint", payload.expectedFingerprint)
    }

    fun clipboardFrame(text: String, mime: String = "text/plain"): JSONObject {
        val bytes = text.toByteArray(Charsets.UTF_8)
        if (bytes.isEmpty() || bytes.size > MAX_CLIPBOARD_BYTES) {
            throw IllegalArgumentException("Clipboard text must be 1..$MAX_CLIPBOARD_BYTES UTF-8 bytes.")
        }
        if (text.contains('\u0000')) {
            throw IllegalArgumentException("Clipboard text cannot contain null characters.")
        }
        return JSONObject().apply {
            put("type", "clipboard")
            put("text", text)
            put("mime", mime)
        }
    }

    private fun sha256Hex(bytes: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
        val sb = StringBuilder(digest.size * 2)
        for (b in digest) {
            sb.append(String.format(Locale.US, "%02x", b))
        }
        return sb.toString()
    }

    private fun constantTimeEquals(a: ByteArray, b: ByteArray): Boolean {
        if (a.size != b.size) return false
        var diff = 0
        for (i in a.indices) {
            diff = diff or (a[i].toInt() xor b[i].toInt())
        }
        return diff == 0
    }
}
