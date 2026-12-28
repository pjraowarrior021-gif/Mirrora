package app.mirrora.companion

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

class MirroraLinkServerTest {

    @Test
    fun trustedFingerprintMatchesCaseInsensitively() {
        val fp = "a1b2c3d4e5f60718293a4b5c6d7e8f90"
        assertTrue(MirroraLinkServer.isTrustedFingerprint(fp.uppercase(), setOf(fp)))
        assertFalse(MirroraLinkServer.isTrustedFingerprint("deadbeef", setOf(fp)))
        assertFalse(MirroraLinkServer.isTrustedFingerprint(fp, emptySet()))
    }

    @Test
    fun pairRateLimitEnforcesGlobalAndPerIpCooldowns() {
        val byIp = ConcurrentHashMap<String, Long>()
        val global = AtomicLong(0L)

        assertTrue(MirroraLinkServer.checkPairRateLimit("192.168.0.10", 10_000L, byIp, global))
        // Immediate retry from another IP blocked by global cooldown (3s)
        assertFalse(MirroraLinkServer.checkPairRateLimit("192.168.0.11", 11_000L, byIp, global))
        // Different IP allowed after global cooldown
        assertTrue(MirroraLinkServer.checkPairRateLimit("192.168.0.11", 13_500L, byIp, global))
        // Same IP still blocked by per-IP cooldown (10s)
        assertFalse(MirroraLinkServer.checkPairRateLimit("192.168.0.10", 18_000L, byIp, global))
        // Same IP allowed after per-IP cooldown
        assertTrue(MirroraLinkServer.checkPairRateLimit("192.168.0.10", 20_500L, byIp, global))
    }
}
