package app.mirrora.companion

import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.PBEKeySpec
import javax.crypto.spec.SecretKeySpec

/**
 * Pure JVM-testable security primitives for the Android companion:
 * - PIN/passphrase validation & PBKDF2-HMAC-SHA256 hashing with constant-time verify
 * - Failed-attempt rate lockout (5 failures -> 60s lockout, matching desktop Security Center)
 * - AES-256-GCM authenticated encryption with per-message random 12-byte nonces (`enc:v1:...`)
 */
object SecurityUtils {
    const val MIN_PIN_LEN = 4
    const val MAX_PIN_LEN = 64
    const val MAX_UNLOCK_FAILURES = 5
    const val UNLOCK_LOCKOUT_MS = 60_000L
    const val ENC_PREFIX = "enc:v1:"

    private const val PBKDF2_ITERATIONS = 120_000
    private const val SALT_BYTES = 16
    private const val KEY_BITS = 256
    private const val GCM_NONCE_BYTES = 12
    private const val GCM_TAG_BITS = 128

    private val rng = SecureRandom()

    fun validatePin(raw: String): String {
        val trimmed = raw.trim()
        if (trimmed.length !in MIN_PIN_LEN..MAX_PIN_LEN) {
            throw IllegalArgumentException("PIN or passphrase must be $MIN_PIN_LEN–$MAX_PIN_LEN characters.")
        }
        if (trimmed.any { it.isISOControl() }) {
            throw IllegalArgumentException("PIN or passphrase cannot contain control characters.")
        }
        return trimmed
    }

    /**
     * Hashes a validated PIN/passphrase into `pbkdf2-sha256$<iters>$<saltB64>$<hashB64>`.
     */
    fun hashPin(rawPin: String, iterations: Int = PBKDF2_ITERATIONS): String {
        val pin = validatePin(rawPin)
        val salt = ByteArray(SALT_BYTES)
        rng.nextBytes(salt)
        val hash = derivePbkdf2(pin, salt, iterations)
        val enc = Base64.getEncoder().withoutPadding()
        return "pbkdf2-sha256\$$iterations\$${enc.encodeToString(salt)}\$${enc.encodeToString(hash)}"
    }

    fun verifyPin(rawPin: String, encoded: String): Boolean {
        val parts = encoded.split('$')
        if (parts.size != 4 || parts[0] != "pbkdf2-sha256") return false
        val iterations = parts[1].toIntOrNull()?.takeIf { it >= 10_000 } ?: return false
        val dec = Base64.getDecoder()
        val salt = try {
            dec.decode(parts[2])
        } catch (_: Exception) {
            return false
        }
        val expected = try {
            dec.decode(parts[3])
        } catch (_: Exception) {
            return false
        }
        if (salt.isEmpty() || expected.isEmpty()) return false
        val actual = derivePbkdf2(rawPin.trim(), salt, iterations, expected.size * 8)
        return LinkProtocol.constantTimeEquals(actual, expected)
    }

    private fun derivePbkdf2(pin: String, salt: ByteArray, iterations: Int, keyBits: Int = KEY_BITS): ByteArray {
        val spec = PBEKeySpec(pin.toCharArray(), salt, iterations, keyBits)
        return try {
            SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256").generateSecret(spec).encoded
        } finally {
            spec.clearPassword()
        }
    }

    /**
     * Tracks repeated unlock failures and enforces a temporary lockout.
     */
    class LockoutTracker(
        var failedAttempts: Int = 0,
        var lockoutUntilMs: Long = 0L,
        private val maxAttempts: Int = MAX_UNLOCK_FAILURES,
        private val lockoutMs: Long = UNLOCK_LOCKOUT_MS,
    ) {
        fun isLockedOut(nowMs: Long): Boolean = lockoutUntilMs > nowMs

        fun remainingSeconds(nowMs: Long): Long {
            if (!isLockedOut(nowMs)) return 0L
            return ((lockoutUntilMs - nowMs) + 999L) / 1000L
        }

        fun recordFailure(nowMs: Long): Boolean {
            if (isLockedOut(nowMs)) return true
            failedAttempts += 1
            if (failedAttempts >= maxAttempts) {
                lockoutUntilMs = nowMs + lockoutMs
                failedAttempts = 0
                return true
            }
            return false
        }

        fun recordSuccess() {
            failedAttempts = 0
            lockoutUntilMs = 0L
        }
    }

    /**
     * AES-256-GCM authenticated encryption box using `enc:v1:<base64(nonce || ciphertext || tag)>`.
     * Matches the at-rest clipboard encryption format in desktop `clipboard.rs`.
     */
    object AesGcmBox {
        fun secretKeyFromBytes(raw: ByteArray): SecretKey {
            require(raw.size == 32) { "AES-256 key must be 32 bytes." }
            return SecretKeySpec(raw, "AES")
        }

        fun encrypt(key: SecretKey, plaintext: String): String {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            val nonce = ByteArray(GCM_NONCE_BYTES)
            rng.nextBytes(nonce)
            cipher.init(Cipher.ENCRYPT_MODE, key, GCMParameterSpec(GCM_TAG_BITS, nonce))
            val ct = cipher.doFinal(plaintext.toByteArray(Charsets.UTF_8))
            val blob = ByteArray(nonce.size + ct.size)
            System.arraycopy(nonce, 0, blob, 0, nonce.size)
            System.arraycopy(ct, 0, blob, nonce.size, ct.size)
            return ENC_PREFIX + Base64.getEncoder().withoutPadding().encodeToString(blob)
        }

        fun decrypt(key: SecretKey, stored: String): String? {
            if (!stored.startsWith(ENC_PREFIX)) return null
            val b64 = stored.removePrefix(ENC_PREFIX)
            val blob = try {
                Base64.getDecoder().decode(b64)
            } catch (_: Exception) {
                return null
            }
            if (blob.size < GCM_NONCE_BYTES + 16) return null
            val nonce = blob.copyOfRange(0, GCM_NONCE_BYTES)
            val ct = blob.copyOfRange(GCM_NONCE_BYTES, blob.size)
            return try {
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(GCM_TAG_BITS, nonce))
                String(cipher.doFinal(ct), Charsets.UTF_8)
            } catch (_: Exception) {
                null
            }
        }
    }
}
