package app.mirrora.companion

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.security.SecureRandom

class SecurityUtilsTest {

    @Test
    fun pinValidationEnforcesBoundsAndNoControlChars() {
        assertEquals("1234", SecurityUtils.validatePin(" 1234 "))
        assertEquals("a".repeat(64), SecurityUtils.validatePin("a".repeat(64)))

        for (bad in listOf("", "123", "a".repeat(65), "12\u000034", "12\n34")) {
            var threw = false
            try {
                SecurityUtils.validatePin(bad)
            } catch (_: IllegalArgumentException) {
                threw = true
            }
            assertTrue("Expected validation failure for bad PIN", threw)
        }
    }

    @Test
    fun pinHashingUsesUniqueSaltAndVerifiesCorrectly() {
        val h1 = SecurityUtils.hashPin("my-secret-pin", iterations = 20_000)
        val h2 = SecurityUtils.hashPin("my-secret-pin", iterations = 20_000)
        assertNotEquals("Each hash should use a random salt", h1, h2)
        assertTrue(h1.startsWith("pbkdf2-sha256$"))
        assertTrue(SecurityUtils.verifyPin("my-secret-pin", h1))
        assertFalse(SecurityUtils.verifyPin("wrong-pin", h1))
        assertFalse(SecurityUtils.verifyPin("my-secret-pin", "corrupt"))
        assertFalse(SecurityUtils.verifyPin("my-secret-pin", "pbkdf2-sha256\$100\$abc\$def"))
    }

    @Test
    fun lockoutTrackerTriggersAfterFiveFailuresAndResets() {
        val tracker = SecurityUtils.LockoutTracker()
        val t0 = 1_000_000L
        repeat(4) {
            assertFalse(tracker.recordFailure(t0 + it))
            assertFalse(tracker.isLockedOut(t0 + it))
        }
        assertTrue(tracker.recordFailure(t0 + 10))
        assertTrue(tracker.isLockedOut(t0 + 11))
        assertEquals(60L, tracker.remainingSeconds(t0 + 11))
        assertFalse(tracker.isLockedOut(t0 + 60_011))

        tracker.recordSuccess()
        assertEquals(0, tracker.failedAttempts)
        assertFalse(tracker.isLockedOut(t0 + 20))
    }

    @Test
    fun aesGcmBoxEncryptsWithRandomNonceAndRejectsTampering() {
        val rng = SecureRandom()
        val rawKey = ByteArray(32).also { rng.nextBytes(it) }
        val wrongKeyBytes = ByteArray(32).also { rng.nextBytes(it) }
        val key = SecurityUtils.AesGcmBox.secretKeyFromBytes(rawKey)
        val wrongKey = SecurityUtils.AesGcmBox.secretKeyFromBytes(wrongKeyBytes)

        val secret = "https://example.com/reset?token=supersecret-🔐"
        val ct1 = SecurityUtils.AesGcmBox.encrypt(key, secret)
        val ct2 = SecurityUtils.AesGcmBox.encrypt(key, secret)

        assertTrue(ct1.startsWith(SecurityUtils.ENC_PREFIX))
        assertNotEquals("Random nonce must produce different ciphertexts", ct1, ct2)
        assertFalse(ct1.contains("supersecret"))
        assertEquals(secret, SecurityUtils.AesGcmBox.decrypt(key, ct1))
        assertEquals(secret, SecurityUtils.AesGcmBox.decrypt(key, ct2))

        // Wrong key fails
        assertNull(SecurityUtils.AesGcmBox.decrypt(wrongKey, ct1))

        // Tampered ciphertext fails
        val tampered = ct1.dropLast(2) + if (ct1.endsWith("AA")) "BB" else "AA"
        assertNull(SecurityUtils.AesGcmBox.decrypt(key, tampered))

        // Invalid prefix / truncated fails
        assertNull(SecurityUtils.AesGcmBox.decrypt(key, "plaintext"))
        assertNull(SecurityUtils.AesGcmBox.decrypt(key, SecurityUtils.ENC_PREFIX + "AAAA"))
    }
}
