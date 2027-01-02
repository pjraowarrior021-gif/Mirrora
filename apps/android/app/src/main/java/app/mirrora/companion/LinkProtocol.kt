package app.mirrora.companion

import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.URI
import java.net.URLDecoder
import java.security.MessageDigest
import java.util.Locale

/**
 * Pure JVM-testable implementation of the MIRRORA Link v1 wire protocol,
 * pairing URI parser, LAN-only IP guard, and discovery beacon codec.
 *
 * Matches `crates/mirrora-net/src/lib.rs`, `crates/mirrora-net/src/discovery.rs`,
 * and `apps/desktop/src-tauri/src/link.rs` byte-for-byte.
 */
object LinkProtocol {
    const val PROTOCOL_VERSION = 1
    const val LINK_PORT = 45_823
    const val DISCOVERY_PORT = 45_824
    const val LINK_ALPN = "mirrora-link/1"
    const val DISCOVERY_MAGIC = "MIRRORA_DISCOVER_V1"
    const val MAX_FRAME_BYTES = 256 * 1024
    const val MAX_CLIPBOARD_BYTES = 64 * 1024
    const val MAX_FILE_CHUNK_BYTES = 128 * 1024
    const val MAX_NOTIFICATION_TEXT_BYTES = 4096
    const val MAX_REMOTE_TEXT_BYTES = 2048
    const val MAX_URI_LENGTH = 4096

    const val CAP_CLIPBOARD = "clipboard"
    const val CAP_FILE_TRANSFER = "file_transfer"
    const val CAP_NOTIFICATIONS = "notifications"
    const val CAP_REMOTE_CONTROL = "remote_control"
    const val CAP_DEVICE_STATUS = "device_status"
    const val CAP_WORKFLOW_TRIGGER = "workflow_trigger"
    const val CAP_INCOMING_PAIR = "incoming_pair"

    val ANDROID_CAPABILITIES: List<String> = listOf(
        CAP_CLIPBOARD,
        CAP_FILE_TRANSFER,
        CAP_NOTIFICATIONS,
        CAP_REMOTE_CONTROL,
        CAP_DEVICE_STATUS,
        CAP_WORKFLOW_TRIGGER,
        CAP_INCOMING_PAIR,
    )

    val ALLOWED_REMOTE_KEYS: Set<String> = setOf(
        "play_pause", "next", "prev", "vol_up", "vol_down", "mute",
        "slide_next", "slide_prev", "slide_start", "slide_end",
        "enter", "escape", "backspace", "tab", "space",
        "up", "down", "left", "right",
    )

    private val WINDOWS_RESERVED_NAMES: Set<String> = setOf(
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    )

    fun effectiveCapabilities(raw: List<String>): List<String> =
        if (raw.isEmpty()) listOf(CAP_CLIPBOARD) else raw

    fun negotiateCapabilities(local: List<String>, remote: List<String>): List<String> {
        val remoteSet = effectiveCapabilities(remote).toSet()
        return local.filter { it in remoteSet }.distinct().sorted()
    }

    fun sanitizeTransferFilename(raw: String): String? {
        val base = raw.split('/', '\\').lastOrNull()?.trim().orEmpty()
        if (base.isEmpty() || base == "." || base == "..") return null
        val badChars = setOf('<', '>', ':', '"', '/', '\\', '|', '?', '*')
        val cleaned = base.filter { !it.isISOControl() && it !in badChars }.trim().trimEnd('.')
        if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") return null
        val stem = cleaned.substringBefore('.').uppercase(Locale.US)
        val safe = if (stem in WINDOWS_RESERVED_NAMES) "_$cleaned" else cleaned
        return safe.take(180).takeIf { it.isNotEmpty() }
    }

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

    data class DiscoveredPeer(
        val deviceId: String,
        val name: String,
        val platform: String,
        val kind: String,
        val port: Int,
        val fingerprint: String,
        val address: String,
    )

    sealed class IncomingMessage {
        data class Hello(
            val deviceId: String,
            val name: String,
            val platform: String,
            val fingerprint: String,
            val protocol: Int,
            val capabilities: List<String> = listOf(CAP_CLIPBOARD),
        ) : IncomingMessage()

        data class PairRequest(
            val code: String,
            val token: String?,
            val deviceId: String,
            val name: String,
            val platform: String,
            val expectedServerFingerprint: String?,
            val capabilities: List<String> = listOf(CAP_CLIPBOARD),
        ) : IncomingMessage()

        data class PairResponse(
            val ok: Boolean,
            val error: String?,
            val deviceId: String?,
            val name: String?,
            val platform: String?,
            val fingerprint: String?,
            val capabilities: List<String> = listOf(CAP_CLIPBOARD),
        ) : IncomingMessage()

        data class Ping(val nonce: Long) : IncomingMessage()
        data class Pong(val nonce: Long) : IncomingMessage()
        data class Clipboard(val text: String, val mime: String) : IncomingMessage()
        data class ClipboardAck(val ok: Boolean, val error: String?) : IncomingMessage()
        data class FileOffer(
            val id: String,
            val name: String,
            val size: Long,
            val mime: String,
            val sha256: String,
            val chunkSize: Int,
        ) : IncomingMessage()
        data class FileAccept(val id: String, val resumeOffset: Long) : IncomingMessage()
        data class FileReject(val id: String, val reason: String) : IncomingMessage()
        data class FileChunk(val id: String, val offset: Long, val dataB64: String) : IncomingMessage()
        data class FileAck(val id: String, val nextOffset: Long) : IncomingMessage()
        data class FilePause(val id: String) : IncomingMessage()
        data class FileCancel(val id: String, val reason: String) : IncomingMessage()
        data class FileComplete(val id: String, val sha256: String, val ok: Boolean, val error: String?) : IncomingMessage()
        data class Notification(
            val id: String,
            val packageName: String,
            val appName: String,
            val title: String,
            val text: String,
            val timestamp: Long,
            val redacted: Boolean,
        ) : IncomingMessage()
        data class NotificationDismiss(val id: String) : IncomingMessage()
        data object NotificationClearAll : IncomingMessage()
        data class RemotePointer(val dx: Int, val dy: Int, val button: String, val action: String) : IncomingMessage()
        data class RemoteKey(val action: String) : IncomingMessage()
        data class RemoteText(val text: String) : IncomingMessage()
        data class RemoteWorkflow(val workflowId: String) : IncomingMessage()
        data class RemoteAck(val ok: Boolean, val error: String?) : IncomingMessage()
        data class DeviceStatus(val batteryPct: Int?, val charging: Boolean?, val platform: String, val appVersion: String) : IncomingMessage()
        data class RingRequest(val action: String) : IncomingMessage()
        data class PanicLock(val reason: String) : IncomingMessage()
        data class Disconnect(val reason: String) : IncomingMessage()
        data class Error(val code: String, val message: String) : IncomingMessage()
        data class Unknown(val type: String) : IncomingMessage()
    }

    /**
     * Unwraps desktop HTTPS-fragment QR wrappers (`#pair?u=<encoded mirrora://pair?...>` or
     * `#mirrora://pair?...`) into a direct `mirrora://pair?...` URI.
     */
    fun unwrapPairingUri(raw: String): String {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return ""
        val fragIdx = trimmed.indexOf('#')
        if (fragIdx >= 0 && fragIdx + 1 < trimmed.length) {
            val fragment = trimmed.substring(fragIdx + 1)
            if (fragment.startsWith("mirrora://pair", ignoreCase = true)) {
                return fragment
            }
            if (fragment.startsWith("pair?", ignoreCase = true)) {
                val fragParams = parseQueryParams(fragment.substringAfter("?"))
                val wrapped = fragParams["u"]?.trim().orEmpty()
                if (wrapped.startsWith("mirrora://pair", ignoreCase = true)) {
                    return wrapped
                }
            }
        }
        return trimmed
    }

    fun parsePairingUri(raw: String): PairingPayload {
        val trimmed = unwrapPairingUri(raw)
        if (trimmed.isEmpty()) throw IllegalArgumentException("Pairing URI is empty.")
        if (trimmed.length > MAX_URI_LENGTH) throw IllegalArgumentException("Pairing URI is too long.")

        val uri = try {
            URI(trimmed)
        } catch (_: Exception) {
            throw IllegalArgumentException("Not a valid MIRRORA pairing URI.")
        }

        if (!"mirrora".equals(uri.scheme, ignoreCase = true) || !"pair".equals(uri.host, ignoreCase = true)) {
            throw IllegalArgumentException("Expected a mirrora://pair URI.")
        }

        val params = parseQueryParams(uri.rawQuery.orEmpty())

        val version = params["v"]?.toIntOrNull()
            ?: throw IllegalArgumentException("Missing pairing version.")
        if (version != PROTOCOL_VERSION) {
            throw IllegalArgumentException("Unsupported pairing version: $version")
        }

        val host = validateHost(params["host"].orEmpty())
        val port = params["port"]?.toIntOrNull()?.takeIf { it in 1..65535 }
            ?: throw IllegalArgumentException("Invalid port.")
        val code = params["code"]
            ?.takeIf { it.length == 6 && it.all { ch -> ch in '0'..'9' } }
            ?: throw IllegalArgumentException("Pairing code must be six digits.")
        val fp = normalizeFingerprint(params["fp"].orEmpty())
            ?: throw IllegalArgumentException("Missing or invalid SHA-256 certificate fingerprint.")
        val deviceId = validatePeerText(params["device_id"], 128)
            ?: throw IllegalArgumentException("Missing or invalid device_id.")
        val name = validatePeerText(params["name"], 64) ?: "MIRRORA device"
        val token = params["token"]?.takeIf { it.isNotBlank() && it.length <= 256 && it.none { ch -> ch.isISOControl() } }

        return PairingPayload(version, host, port, code, token, fp, deviceId, name)
    }

    fun parseQueryParams(rawQuery: String): Map<String, String> {
        if (rawQuery.isBlank()) return emptyMap()
        val out = LinkedHashMap<String, String>()
        for (pair in rawQuery.split('&')) {
            if (pair.isEmpty()) continue
            val idx = pair.indexOf('=')
            val key = if (idx >= 0) pair.substring(0, idx) else pair
            val value = if (idx >= 0) pair.substring(idx + 1) else ""
            val decodedKey = URLDecoder.decode(key, "UTF-8")
            val decodedValue = URLDecoder.decode(value, "UTF-8")
            out.putIfAbsent(decodedKey, decodedValue)
        }
        return out
    }

    fun validateHost(raw: String): String {
        var host = raw.trim()
        // If someone pastes "192.168.1.10:45823" into the host field, strip the trailing port.
        if (!host.startsWith("[") && host.count { it == ':' } == 1) {
            val possiblePort = host.substringAfter(':').toIntOrNull()
            if (possiblePort != null && possiblePort in 1..65535) {
                host = host.substringBefore(':')
            }
        }
        host = host.removePrefix("[").removeSuffix("]")
        if (host.isEmpty() || host.length > 253 || host.any { it.isISOControl() || it.isWhitespace() || it == '/' || it == '\\' }) {
            throw IllegalArgumentException("Enter a valid local IP address or .local host name.")
        }
        return host
    }

    /**
     * Validates that an address belongs to loopback, RFC1918 private LAN, link-local,
     * IPv6 unique local (fc00::/7), or IPv6 link-local (fe80::/10).
     * Mirrors `is_local_ip` in `apps/desktop/src-tauri/src/link.rs`.
     */
    fun isLocalIp(address: InetAddress): Boolean {
        return when (address) {
            is Inet4Address -> {
                if (address.isLoopbackAddress || address.isSiteLocalAddress || address.isLinkLocalAddress) {
                    return true
                }
                val b = address.address
                val b0 = b[0].toInt() and 0xFF
                val b1 = b[1].toInt() and 0xFF
                // 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16, 127.0.0.0/8
                b0 == 10 ||
                    b0 == 127 ||
                    (b0 == 172 && b1 in 16..31) ||
                    (b0 == 192 && b1 == 168) ||
                    (b0 == 169 && b1 == 254)
            }
            is Inet6Address -> {
                if (address.isLoopbackAddress || address.isLinkLocalAddress) {
                    return true
                }
                val b = address.address
                // Unique Local Address (fc00::/7)
                if ((b[0].toInt() and 0xFE) == 0xFC) return true
                // Link-local (fe80::/10)
                if ((b[0].toInt() and 0xFF) == 0xFE && (b[1].toInt() and 0xC0) == 0x80) return true
                // IPv4-mapped IPv6 (::ffff:a.b.c.d)
                val isMapped = (0..9).all { b[it].toInt() == 0 } &&
                    (b[10].toInt() and 0xFF) == 0xFF &&
                    (b[11].toInt() and 0xFF) == 0xFF
                if (isMapped) {
                    val v4Bytes = b.copyOfRange(12, 16)
                    val v4 = InetAddress.getByAddress(v4Bytes)
                    return isLocalIp(v4)
                }
                false
            }
            else -> false
        }
    }

    /**
     * Parses a numeric IP literal without DNS lookup if possible, or returns true for `.local` hostnames
     * (whose resolved addresses must still pass [isLocalIp] before connecting).
     */
    fun isLocalHostOrIpLiteral(host: String): Boolean {
        val h = host.trim().lowercase(Locale.US).removePrefix("[").removeSuffix("]")
        if (h.isEmpty()) return false
        if (h == "localhost" || h.endsWith(".local")) return true
        val parsed = tryParseIpLiteral(h) ?: return false
        return isLocalIp(parsed)
    }

    private fun tryParseIpLiteral(host: String): InetAddress? {
        val ipv4 = Regex("^(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})$").matchEntire(host)
        if (ipv4 != null) {
            val bytes = ByteArray(4)
            for (i in 0..3) {
                val octet = ipv4.groupValues[i + 1].toIntOrNull() ?: return null
                if (octet !in 0..255) return null
                bytes[i] = octet.toByte()
            }
            return InetAddress.getByAddress(bytes)
        }
        if (host.contains(':')) {
            return try {
                InetAddress.getByName(host)
            } catch (_: Exception) {
                null
            }
        }
        return null
    }

    fun normalizeFingerprint(raw: String): String? {
        val cleaned = raw.trim().replace(":", "").replace(" ", "").lowercase(Locale.US)
        if (cleaned.length != 64 || !cleaned.all { it in '0'..'9' || it in 'a'..'f' }) {
            return null
        }
        return cleaned
    }

    fun formatFingerprint(hexFp: String): String {
        val upper = hexFp.trim().replace(":", "").replace(" ", "").uppercase(Locale.US)
        return upper.chunked(4).joinToString(":")
    }

    fun shortFingerprint(hexFp: String): String {
        val clean = hexFp.trim().replace(":", "").replace(" ", "").uppercase(Locale.US)
        return if (clean.length >= 16) {
            "${clean.substring(0, 8)}…${clean.substring(clean.length - 8)}"
        } else {
            clean
        }
    }

    fun validatePeerText(value: String?, maxChars: Int): String? {
        val trimmed = value?.trim().orEmpty()
        if (trimmed.isEmpty() || trimmed.length > maxChars || trimmed.any { it.isISOControl() }) {
            return null
        }
        return trimmed
    }

    fun validateClipboardText(text: String): String {
        val bytes = text.toByteArray(Charsets.UTF_8)
        if (bytes.isEmpty()) {
            throw IllegalArgumentException("Clipboard text is empty.")
        }
        if (bytes.size > MAX_CLIPBOARD_BYTES) {
            throw IllegalArgumentException("Clipboard text exceeds the 64 KB Link limit.")
        }
        if (text.contains('\u0000')) {
            throw IllegalArgumentException("Clipboard text cannot contain null characters.")
        }
        return text
    }

    fun sha256Hex(bytes: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
        val sb = StringBuilder(digest.size * 2)
        for (b in digest) {
            sb.append(String.format(Locale.US, "%02x", b))
        }
        return sb.toString()
    }

    fun constantTimeEquals(a: ByteArray, b: ByteArray): Boolean {
        if (a.size != b.size) return false
        var diff = 0
        for (i in a.indices) {
            diff = diff or (a[i].toInt() xor b[i].toInt())
        }
        return diff == 0
    }

    // ---- Frame I/O (4-byte big-endian length prefix + UTF-8 JSON) ----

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

    // ---- Frame Builders ----

    fun helloFrame(
        deviceId: String,
        deviceName: String,
        fingerprintHex: String,
        platform: String = "android",
        capabilities: List<String> = ANDROID_CAPABILITIES,
    ): JSONObject = JSONObject().apply {
        put("type", "hello")
        put("device_id", deviceId)
        put("name", deviceName)
        put("platform", platform)
        put("fingerprint", fingerprintHex.lowercase(Locale.US))
        put("protocol", PROTOCOL_VERSION)
        put("capabilities", org.json.JSONArray(capabilities))
    }

    fun pairRequestFrame(
        code: String,
        token: String?,
        deviceId: String,
        deviceName: String,
        expectedServerFingerprint: String?,
        platform: String = "android",
        capabilities: List<String> = ANDROID_CAPABILITIES,
    ): JSONObject = JSONObject().apply {
        put("type", "pair_request")
        put("code", code)
        if (token != null) put("token", token) else put("token", JSONObject.NULL)
        put("device_id", deviceId)
        put("name", deviceName)
        put("platform", platform)
        if (expectedServerFingerprint != null) {
            put("expected_server_fingerprint", expectedServerFingerprint.lowercase(Locale.US))
        } else {
            put("expected_server_fingerprint", JSONObject.NULL)
        }
        put("capabilities", org.json.JSONArray(capabilities))
    }

    fun pairRequestFrame(
        payload: PairingPayload,
        deviceId: String,
        deviceName: String,
    ): JSONObject = pairRequestFrame(
        code = payload.code,
        token = payload.token,
        deviceId = deviceId,
        deviceName = deviceName,
        expectedServerFingerprint = payload.expectedFingerprint,
    )

    fun pingFrame(nonce: Long): JSONObject = JSONObject().apply {
        put("type", "ping")
        put("nonce", nonce)
    }

    fun pongFrame(nonce: Long): JSONObject = JSONObject().apply {
        put("type", "pong")
        put("nonce", nonce)
    }

    fun clipboardFrame(text: String, mime: String = "text/plain"): JSONObject {
        val valid = validateClipboardText(text)
        return JSONObject().apply {
            put("type", "clipboard")
            put("text", valid)
            put("mime", mime.ifBlank { "text/plain" })
        }
    }

    fun clipboardAckFrame(ok: Boolean, error: String? = null): JSONObject = JSONObject().apply {
        put("type", "clipboard_ack")
        put("ok", ok)
        if (error != null) put("error", error) else put("error", JSONObject.NULL)
    }

    fun disconnectFrame(reason: String = "Closed on Android companion."): JSONObject = JSONObject().apply {
        put("type", "disconnect")
        put("reason", reason)
    }

    fun remoteKeyFrame(action: String): JSONObject {
        require(action in ALLOWED_REMOTE_KEYS) { "Unsupported remote key: $action" }
        return JSONObject().apply {
            put("type", "remote_key")
            put("action", action)
        }
    }

    // ---- Frame Parser ----

    fun parseIncomingMessage(json: JSONObject): IncomingMessage {
        val type = json.optString("type", "")
        return when (type) {
            "hello" -> IncomingMessage.Hello(
                deviceId = json.optString("device_id", ""),
                name = json.optString("name", "MIRRORA device"),
                platform = json.optString("platform", "unknown"),
                fingerprint = json.optString("fingerprint", "").lowercase(Locale.US),
                protocol = json.optInt("protocol", 0),
                capabilities = json.optStringList("capabilities").ifEmpty { listOf(CAP_CLIPBOARD) },
            )
            "pair_request" -> IncomingMessage.PairRequest(
                code = json.optString("code", ""),
                token = json.optNullableString("token"),
                deviceId = json.optString("device_id", ""),
                name = json.optString("name", "MIRRORA device"),
                platform = json.optString("platform", "unknown"),
                expectedServerFingerprint = json.optNullableString("expected_server_fingerprint")?.lowercase(Locale.US),
                capabilities = json.optStringList("capabilities").ifEmpty { listOf(CAP_CLIPBOARD) },
            )
            "pair_response" -> IncomingMessage.PairResponse(
                ok = json.optBoolean("ok", false),
                error = json.optNullableString("error"),
                deviceId = json.optNullableString("device_id"),
                name = json.optNullableString("name"),
                platform = json.optNullableString("platform"),
                fingerprint = json.optNullableString("fingerprint")?.lowercase(Locale.US),
                capabilities = json.optStringList("capabilities").ifEmpty { listOf(CAP_CLIPBOARD) },
            )
            "ping" -> IncomingMessage.Ping(json.optLong("nonce", 0L))
            "pong" -> IncomingMessage.Pong(json.optLong("nonce", 0L))
            "clipboard" -> IncomingMessage.Clipboard(
                text = json.optString("text", ""),
                mime = json.optString("mime", "text/plain"),
            )
            "clipboard_ack" -> IncomingMessage.ClipboardAck(
                ok = json.optBoolean("ok", false),
                error = json.optNullableString("error"),
            )
            "file_offer" -> IncomingMessage.FileOffer(
                id = json.optString("id", ""),
                name = json.optString("name", ""),
                size = json.optLong("size", 0L),
                mime = json.optString("mime", "application/octet-stream"),
                sha256 = json.optString("sha256", "").lowercase(Locale.US),
                chunkSize = json.optInt("chunk_size", MAX_FILE_CHUNK_BYTES),
            )
            "file_accept" -> IncomingMessage.FileAccept(
                id = json.optString("id", ""),
                resumeOffset = json.optLong("resume_offset", 0L),
            )
            "file_reject" -> IncomingMessage.FileReject(
                id = json.optString("id", ""),
                reason = json.optString("reason", "Rejected"),
            )
            "file_chunk" -> IncomingMessage.FileChunk(
                id = json.optString("id", ""),
                offset = json.optLong("offset", 0L),
                dataB64 = json.optString("data_b64", ""),
            )
            "file_ack" -> IncomingMessage.FileAck(
                id = json.optString("id", ""),
                nextOffset = json.optLong("next_offset", 0L),
            )
            "file_pause" -> IncomingMessage.FilePause(json.optString("id", ""))
            "file_cancel" -> IncomingMessage.FileCancel(
                id = json.optString("id", ""),
                reason = json.optString("reason", "Canceled"),
            )
            "file_complete" -> IncomingMessage.FileComplete(
                id = json.optString("id", ""),
                sha256 = json.optString("sha256", "").lowercase(Locale.US),
                ok = json.optBoolean("ok", false),
                error = json.optNullableString("error"),
            )
            "notification" -> IncomingMessage.Notification(
                id = json.optString("id", ""),
                packageName = json.optString("package_name", ""),
                appName = json.optString("app_name", ""),
                title = json.optString("title", ""),
                text = json.optString("text", ""),
                timestamp = json.optLong("timestamp", 0L),
                redacted = json.optBoolean("redacted", false),
            )
            "notification_dismiss" -> IncomingMessage.NotificationDismiss(json.optString("id", ""))
            "notification_clear_all" -> IncomingMessage.NotificationClearAll
            "remote_pointer" -> IncomingMessage.RemotePointer(
                dx = json.optInt("dx", 0),
                dy = json.optInt("dy", 0),
                button = json.optString("button", ""),
                action = json.optString("action", "move"),
            )
            "remote_key" -> IncomingMessage.RemoteKey(json.optString("action", ""))
            "remote_text" -> IncomingMessage.RemoteText(json.optString("text", ""))
            "remote_workflow" -> IncomingMessage.RemoteWorkflow(json.optString("workflow_id", ""))
            "remote_ack" -> IncomingMessage.RemoteAck(
                ok = json.optBoolean("ok", false),
                error = json.optNullableString("error"),
            )
            "device_status" -> IncomingMessage.DeviceStatus(
                batteryPct = if (json.has("battery_pct") && !json.isNull("battery_pct")) json.optInt("battery_pct") else null,
                charging = if (json.has("charging") && !json.isNull("charging")) json.optBoolean("charging") else null,
                platform = json.optString("platform", "unknown"),
                appVersion = json.optString("app_version", ""),
            )
            "ring_request" -> IncomingMessage.RingRequest(json.optString("action", "start"))
            "panic_lock" -> IncomingMessage.PanicLock(json.optString("reason", "Panic lock"))
            "disconnect" -> IncomingMessage.Disconnect(
                reason = json.optString("reason", "Disconnected"),
            )
            "error" -> IncomingMessage.Error(
                code = json.optString("code", "error"),
                message = json.optString("message", "Unknown peer error"),
            )
            else -> IncomingMessage.Unknown(type)
        }
    }

    fun parseDiscoveryBeacon(jsonText: String, sourceAddress: String): DiscoveredPeer? {
        return try {
            val obj = JSONObject(jsonText)
            val version = obj.optInt("v", 0)
            val port = obj.optInt("port", 0)
            val fp = normalizeFingerprint(obj.optString("fingerprint", "")) ?: return null
            val deviceId = validatePeerText(obj.optString("deviceId", ""), 128) ?: return null
            if (version != PROTOCOL_VERSION || port !in 1..65535) return null
            val name = validatePeerText(obj.optString("name", ""), 64) ?: "MIRRORA PC"
            val platform = validatePeerText(obj.optString("platform", ""), 32) ?: "unknown"
            val kind = validatePeerText(obj.optString("kind", ""), 32) ?: "windows_pc"
            DiscoveredPeer(deviceId, name, platform, kind, port, fp, sourceAddress)
        } catch (_: Exception) {
            null
        }
    }

    private fun JSONObject.optNullableString(key: String): String? {
        if (!has(key) || isNull(key)) return null
        return optString(key, "").takeIf { it.isNotEmpty() }
    }

    private fun JSONObject.optStringList(key: String): List<String> {
        val arr = optJSONArray(key) ?: return emptyList()
        val out = ArrayList<String>(arr.length())
        for (i in 0 until arr.length()) {
            val s = arr.optString(i, "")
            if (s.isNotEmpty()) out.add(s)
        }
        return out
    }
}
