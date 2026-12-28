package app.mirrora.companion

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.security.SecureRandom

class VaultV2Test {

    @Test
    fun roundTripsEncryptedFilenameAndPayload() {
        val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val payload = "MIRRORA Vault v2 cross-platform test payload".toByteArray(Charsets.UTF_8)
        val container = VaultV2.encrypt(payload, "secret-notes.txt", key)

        // Ensure original filename is NOT stored in cleartext anywhere inside the container.
        val needle = "secret-notes.txt".toByteArray(Charsets.UTF_8)
        val foundPlain = container.indices.any { i ->
            i + needle.size <= container.size && container.copyOfRange(i, i + needle.size).contentEquals(needle)
        }
        assertFalse("Vault v2 must encrypt original filename", foundPlain)

        val decrypted = VaultV2.decrypt(container, key)
        assertEquals("secret-notes.txt", decrypted.originalName)
        assertTrue(payload.contentEquals(decrypted.bytes))
    }

    @Test(expected = Exception::class)
    fun wrongKeyFailsClosed() {
        val key1 = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val key2 = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val container = VaultV2.encrypt("top secret".toByteArray(Charsets.UTF_8), "a.txt", key1)
        VaultV2.decrypt(container, key2)
    }
}
