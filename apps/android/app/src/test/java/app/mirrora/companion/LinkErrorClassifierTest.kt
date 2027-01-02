package app.mirrora.companion

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkErrorClassifierTest {

    @Test
    fun checksSameIpv4Subnet() {
        assertEquals(true, LinkErrorClassifier.isSameIpv4Subnet("192.168.1.20", "192.168.1.42"))
        assertEquals(false, LinkErrorClassifier.isSameIpv4Subnet("192.168.1.20", "192.168.2.42"))
        assertEquals(false, LinkErrorClassifier.isSameIpv4Subnet("10.0.0.5", "192.168.1.5"))
        assertNull(LinkErrorClassifier.isSameIpv4Subnet(null, "192.168.1.5"))
        assertNull(LinkErrorClassifier.isSameIpv4Subnet("192.168.1.5", "studio-pc.local"))
    }

    @Test
    fun classifiesWrongCodeExpiredQrAndLockout() {
        assertEquals(
            LinkErrorClassifier.Kind.WRONG_CODE,
            LinkErrorClassifier.classify("Incorrect pairing code.").kind,
        )
        assertEquals(
            LinkErrorClassifier.Kind.EXPIRED_QR,
            LinkErrorClassifier.classify("No pairing window is open on this computer.").kind,
        )
        assertEquals(
            LinkErrorClassifier.Kind.EXPIRED_QR,
            LinkErrorClassifier.classify("The QR pairing token is invalid or expired.").kind,
        )
        assertEquals(
            LinkErrorClassifier.Kind.LOCKED_OUT,
            LinkErrorClassifier.classify("Too many failed pairing attempts. Try again in 240 seconds.").kind,
        )
    }

    @Test
    fun classifiesDifferentWifiFirewallAndNonLan() {
        val noWifi = LinkErrorClassifier.classify("Connection timed out", phoneIp = null, targetHost = "192.168.1.42")
        assertEquals(LinkErrorClassifier.Kind.DIFFERENT_WIFI, noWifi.kind)

        val diffSubnet = LinkErrorClassifier.classify("Connection timed out", phoneIp = "192.168.0.10", targetHost = "192.168.1.42")
        assertEquals(LinkErrorClassifier.Kind.DIFFERENT_WIFI, diffSubnet.kind)

        val firewall = LinkErrorClassifier.classify("Connection refused", phoneIp = "192.168.1.10", targetHost = "192.168.1.42", targetPort = 45823)
        assertEquals(LinkErrorClassifier.Kind.FIREWALL_BLOCKED, firewall.kind)
        assertTrue(firewall.actionHint.contains("45823"))
        assertTrue(firewall.actionHint.contains("45824"))

        val nonLan = LinkErrorClassifier.classify("Blocked non-local address: MIRRORA Link only connects on your local Wi-Fi network.")
        assertEquals(LinkErrorClassifier.Kind.NON_LAN_BLOCKED, nonLan.kind)
    }

    @Test
    fun classifiesCertMismatchRevokedApprovalAndProtocol() {
        assertEquals(
            LinkErrorClassifier.Kind.CERT_MISMATCH,
            LinkErrorClassifier.classify("Server certificate fingerprint mismatch.").kind,
        )
        assertEquals(
            LinkErrorClassifier.Kind.REVOKED,
            LinkErrorClassifier.classify("This device has been revoked on this computer.").kind,
        )
        assertEquals(
            LinkErrorClassifier.Kind.APPROVAL_DENIED,
            LinkErrorClassifier.classify("The connection was not approved on this computer.").kind,
        )
        assertEquals(
            LinkErrorClassifier.Kind.PROTOCOL_ERROR,
            LinkErrorClassifier.classify("Unsupported MIRRORA Link protocol version.").kind,
        )
        assertEquals(
            LinkErrorClassifier.Kind.DISCONNECTED,
            LinkErrorClassifier.classify("Connection lost: EOF").kind,
        )
        val sysErr = LinkErrorClassifier.classify("Pairing failed: Read error: ssl=0xb400: I/O error during system call, Success")
        assertEquals(LinkErrorClassifier.Kind.DISCONNECTED, sysErr.kind)
        assertTrue(sysErr.title.contains("TLS 1.3"))
        assertFalse(LinkErrorClassifier.classify("something random").asSingleLine().isBlank())
    }
}
