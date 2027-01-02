package app.mirrora.companion

import java.util.Locale

/**
 * Pure JVM-testable classifier that converts raw MIRRORA Link server errors and socket
 * exceptions into clear, actionable guidance for the user:
 * wrong code, expired QR, different Wi-Fi/subnet, blocked firewall, PC asleep, cert mismatch, etc.
 */
object LinkErrorClassifier {

    enum class Kind {
        WRONG_CODE,
        EXPIRED_QR,
        LOCKED_OUT,
        CERT_MISMATCH,
        DIFFERENT_WIFI,
        FIREWALL_BLOCKED,
        NON_LAN_BLOCKED,
        REVOKED,
        APPROVAL_DENIED,
        PROTOCOL_ERROR,
        DISCONNECTED,
        UNKNOWN,
    }

    data class FriendlyError(
        val kind: Kind,
        val title: String,
        val detail: String,
        val actionHint: String,
    ) {
        fun asSingleLine(): String = "$title — $actionHint"
    }

    /**
     * Returns true when both strings are IPv4 literals on the same /24 subnet.
     * Returns null when either value is missing or not an IPv4 literal.
     */
    fun isSameIpv4Subnet(phoneIp: String?, targetHost: String?): Boolean? {
        val a = parseIpv4(phoneIp) ?: return null
        val b = parseIpv4(targetHost) ?: return null
        return a[0] == b[0] && a[1] == b[1] && a[2] == b[2]
    }

    private fun parseIpv4(raw: String?): IntArray? {
        val trimmed = raw?.trim().orEmpty()
        val match = Regex("^(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})$").matchEntire(trimmed) ?: return null
        val out = IntArray(4)
        for (i in 0..3) {
            val v = match.groupValues[i + 1].toIntOrNull() ?: return null
            if (v !in 0..255) return null
            out[i] = v
        }
        return out
    }

    fun classify(
        rawMessage: String,
        phoneIp: String? = null,
        targetHost: String? = null,
        targetPort: Int = LinkProtocol.LINK_PORT,
    ): FriendlyError {
        val m = rawMessage.trim()
        val lower = m.lowercase(Locale.US)

        if (lower.contains("non-local") || lower.contains("blocked non-local") || lower.contains("only connects on your local")) {
            return FriendlyError(
                Kind.NON_LAN_BLOCKED,
                "Non-local address blocked",
                m,
                "MIRRORA Link only allows private Wi-Fi/LAN addresses. Connect both devices to the same home Wi-Fi.",
            )
        }

        if (lower.contains("incorrect pairing code") || lower.contains("wrong code")) {
            return FriendlyError(
                Kind.WRONG_CODE,
                "Wrong 6-digit pairing code",
                "The PC rejected the code you entered.",
                "Check the current 6-digit code shown in Windows MIRRORA → Connectivity and try again.",
            )
        }

        if (
            lower.contains("no pairing window") ||
            lower.contains("qr pairing token is invalid") ||
            lower.contains("expired") ||
            lower.contains("unexpected pairing token")
        ) {
            return FriendlyError(
                Kind.EXPIRED_QR,
                "Pairing window closed or expired",
                "The PC's single-use pairing window was not open or had already expired.",
                "Open Windows MIRRORA -> Connectivity -> MIRRORA Link -> click 'Create pairing window' (or 'New code'), then scan the fresh QR immediately.",
            )
        }

        if (
            lower.contains("incompatible_digest") ||
            lower.contains("ecdsamethoddosign") ||
            lower.contains("keystore operation failed") ||
            lower.contains("i/o error during system call")
        ) {
            return FriendlyError(
                Kind.DISCONNECTED,
                "TLS 1.3 handshake interrupted",
                m,
                "Make sure both apps are updated, the pairing window is open on Windows, and if this repeats rotate this phone's identity in Security.",
            )
        }

        if (lower.contains("too many failed") || lower.contains("locked out") || lower.contains("rate_limited")) {
            return FriendlyError(
                Kind.LOCKED_OUT,
                "Pairing temporarily locked",
                m,
                "Wait for the cooldown on your PC before trying again (triggered after 5 wrong attempts).",
            )
        }

        if (lower.contains("revoked")) {
            return FriendlyError(
                Kind.REVOKED,
                "Device revoked on PC",
                "This phone's trust was revoked in Windows MIRRORA.",
                "Remove this PC under Devices on the phone, then pair again from Windows Connectivity.",
            )
        }

        if (lower.contains("not approved") || lower.contains("approval_denied") || lower.contains("declined")) {
            return FriendlyError(
                Kind.APPROVAL_DENIED,
                "Connection declined on PC",
                "The connection or manual pairing fingerprint was not approved on Windows.",
                "Try again and click Approve on the Windows MIRRORA prompt.",
            )
        }

        if (
            lower.contains("fingerprint mismatch") ||
            lower.contains("does not match") ||
            lower.contains("certificate") && lower.contains("pin") ||
            lower.contains("identity does not match")
        ) {
            return FriendlyError(
                Kind.CERT_MISMATCH,
                "Certificate fingerprint mismatch",
                "The PC's TLS certificate did not match what was expected.",
                "This protects you from stale QRs or wrong devices. Re-scan a fresh QR from your PC; do not bypass pinning.",
            )
        }

        val isNetworkUnreachable = lower.contains("timed out") ||
            lower.contains("timeout") ||
            lower.contains("connection refused") ||
            lower.contains("econnrefused") ||
            lower.contains("ehostunreach") ||
            lower.contains("enetunreach") ||
            lower.contains("no route to host") ||
            lower.contains("network is unreachable") ||
            lower.contains("unknownhost") ||
            lower.contains("unable to resolve") ||
            lower.contains("connectexception") ||
            lower.contains("sockettimeoutexception")

        if (isNetworkUnreachable) {
            if (phoneIp.isNullOrBlank()) {
                return FriendlyError(
                    Kind.DIFFERENT_WIFI,
                    "Phone is not on local Wi-Fi",
                    "No private Wi-Fi IPv4 address was detected.",
                    "Turn off mobile-only mode, join the same Wi-Fi as your PC, and try again.",
                )
            }
            val sameSubnet = isSameIpv4Subnet(phoneIp, targetHost)
            if (sameSubnet == false) {
                return FriendlyError(
                    Kind.DIFFERENT_WIFI,
                    "Different Wi-Fi network detected",
                    "Phone IP is $phoneIp, but target PC is $targetHost.",
                    "Join the exact same Wi-Fi network (avoid Guest Wi-Fi / AP isolation), then scan or rediscover the PC.",
                )
            }
            val hostLabel = targetHost ?: "PC"
            val endpoint = if (hostLabel.contains(":")) hostLabel else "$hostLabel:$targetPort"
            return FriendlyError(
                Kind.FIREWALL_BLOCKED,
                "Cannot reach PC (firewall or asleep)",
                "No reply from $endpoint.",
                "1) Confirm Link listener is started on Windows. 2) Allow TCP $targetPort & UDP ${LinkProtocol.DISCOVERY_PORT} in Windows Firewall (Private network). 3) Check that the PC is awake.",
            )
        }

        if (lower.contains("protocol") || lower.contains("unsupported") || lower.contains("malformed")) {
            return FriendlyError(
                Kind.PROTOCOL_ERROR,
                "Protocol version mismatch",
                m,
                "Make sure both Windows MIRRORA and this Android app are updated to compatible versions.",
            )
        }

        if (lower.contains("connection lost") || lower.contains("closed") || lower.contains("eof") || lower.contains("reset")) {
            return FriendlyError(
                Kind.DISCONNECTED,
                "Connection closed",
                m,
                "If your PC went to sleep or Wi-Fi switched, MIRRORA will reconnect automatically when enabled.",
            )
        }

        return FriendlyError(
            Kind.UNKNOWN,
            "Connection error",
            m.ifBlank { "An unexpected error occurred." },
            "Check Wi-Fi, verify Link listener is running on Windows, and retry.",
        )
    }
}
