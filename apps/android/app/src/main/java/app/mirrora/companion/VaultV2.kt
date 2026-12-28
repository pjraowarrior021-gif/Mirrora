package app.mirrora.companion

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Pure-JVM implementation of the MIRRORA Vault v2 container format.
 * Matches `crates/mirrora-transfer/src/vault.rs` byte-for-byte:
 *   magic (8): "MRVLT01\0"
 *   version (1): 2
 *   chunk_size (4 BE): 4 MiB
 *   plaintext_len (8 BE)
 *   sha256 (32)
 *   base_nonce (12)
 *   name_len (2 BE): 0 in v2 (original name is encrypted in the first chunk with index u32::MAX)
 *   encrypted_name_len (4 BE) + AES-256-GCM ciphertext+tag
 *   repeated data chunks: ciphertext_len (4 BE) + AES-256-GCM ciphertext+tag
 */
object VaultV2 {
    val MAGIC = byteArrayOf(
        'M'.code.toByte(), 'R'.code.toByte(), 'V'.code.toByte(), 'L'.code.toByte(),
        'T'.code.toByte(), '0'.code.toByte(), '1'.code.toByte(), 0,
    )
    const val VERSION: Byte = 2
    const val CHUNK_SIZE: Int = 4 * 1024 * 1024
    private const val NAME_CHUNK_INDEX: Long = 0xFFFF_FFFFL
    private const val TAG_BITS = 128

    data class DecryptedEntry(
        val originalName: String,
        val bytes: ByteArray,
        val sha256Hex: String,
    )

    fun encrypt(plainBytes: ByteArray, originalName: String, key: ByteArray): ByteArray {
        require(key.size == 32) { "Vault key must be 32 bytes (AES-256)." }
        val digest = MessageDigest.getInstance("SHA-256").digest(plainBytes)
        val baseNonce = ByteArray(12).also { SecureRandom().nextBytes(it) }
        val header = buildHeader(CHUNK_SIZE, plainBytes.size.toLong(), digest, baseNonce)

        val out = ByteArrayOutputStream()
        val dos = DataOutputStream(out)
        dos.write(header)

        // Encrypt original filename at chunk index u32::MAX
        val nameCt = gcmEncrypt(key, nonceFor(baseNonce, NAME_CHUNK_INDEX), aadFor(header, NAME_CHUNK_INDEX), originalName.toByteArray(Charsets.UTF_8))
        dos.writeInt(nameCt.size)
        dos.write(nameCt)

        // Encrypt payload in 4 MiB chunks
        var offset = 0
        var idx = 0L
        while (offset < plainBytes.size) {
            val end = minOf(offset + CHUNK_SIZE, plainBytes.size)
            val slice = plainBytes.copyOfRange(offset, end)
            val ct = gcmEncrypt(key, nonceFor(baseNonce, idx), aadFor(header, idx), slice)
            dos.writeInt(ct.size)
            dos.write(ct)
            offset = end
            idx++
        }
        dos.flush()
        return out.toByteArray()
    }

    fun decrypt(container: ByteArray, key: ByteArray): DecryptedEntry {
        require(key.size == 32) { "Vault key must be 32 bytes (AES-256)." }
        val dis = DataInputStream(ByteArrayInputStream(container))
        val magic = ByteArray(8)
        dis.readFully(magic)
        require(magic.contentEquals(MAGIC)) { "Invalid MIRRORA Vault container magic." }

        val version = dis.readByte()
        require(version == VERSION) { "Unsupported vault version: $version" }

        val chunkSize = dis.readInt()
        require(chunkSize > 0 && chunkSize <= 64 * 1024 * 1024) { "Invalid chunk size." }
        val plaintextLen = dis.readLong()
        require(plaintextLen >= 0L) { "Invalid plaintext length." }

        val digest = ByteArray(32)
        dis.readFully(digest)
        val baseNonce = ByteArray(12)
        dis.readFully(baseNonce)
        val nameLen = dis.readUnsignedShort()
        val cleartextName = ByteArray(nameLen)
        dis.readFully(cleartextName)

        val header = buildHeader(chunkSize, plaintextLen, digest, baseNonce, cleartextName)

        val nctLen = dis.readInt()
        require(nctLen in 16..(1024 + 16)) { "Invalid encrypted filename length." }
        val nct = ByteArray(nctLen)
        dis.readFully(nct)
        val namePlain = gcmDecrypt(key, nonceFor(baseNonce, NAME_CHUNK_INDEX), aadFor(header, NAME_CHUNK_INDEX), nct)
        val originalName = String(namePlain, Charsets.UTF_8)

        val expectedChunks = if (plaintextLen == 0L) 0L else (plaintextLen + chunkSize - 1) / chunkSize
        val plainOut = ByteArrayOutputStream(plaintextLen.toInt().coerceAtLeast(0))
        for (idx in 0L until expectedChunks) {
            val ctLen = dis.readInt()
            require(ctLen >= 16 && ctLen <= chunkSize + 16) { "Corrupt chunk length." }
            val ct = ByteArray(ctLen)
            dis.readFully(ct)
            val chunkPlain = gcmDecrypt(key, nonceFor(baseNonce, idx), aadFor(header, idx), ct)
            plainOut.write(chunkPlain)
        }
        val plainBytes = plainOut.toByteArray()
        require(plainBytes.size.toLong() == plaintextLen) { "Vault plaintext length mismatch." }
        val actualDigest = MessageDigest.getInstance("SHA-256").digest(plainBytes)
        require(LinkProtocol.constantTimeEquals(actualDigest, digest)) { "Vault SHA-256 integrity check failed." }

        val shaHex = LinkProtocol.sha256Hex(plainBytes)
        return DecryptedEntry(originalName, plainBytes, shaHex)
    }

    private fun buildHeader(
        chunkSize: Int,
        plaintextLen: Long,
        digest: ByteArray,
        baseNonce: ByteArray,
        name: ByteArray = ByteArray(0),
    ): ByteArray {
        val out = ByteArrayOutputStream(8 + 1 + 4 + 8 + 32 + 12 + 2 + name.size)
        val dos = DataOutputStream(out)
        dos.write(MAGIC)
        dos.writeByte(VERSION.toInt())
        dos.writeInt(chunkSize)
        dos.writeLong(plaintextLen)
        dos.write(digest)
        dos.write(baseNonce)
        dos.writeShort(name.size)
        dos.write(name)
        dos.flush()
        return out.toByteArray()
    }

    private fun nonceFor(base: ByteArray, index: Long): ByteArray {
        val nonce = base.copyOf()
        for (i in 0 until 8) {
            val shift = (7 - i) * 8
            nonce[4 + i] = (nonce[4 + i].toInt() xor ((index ushr shift) and 0xFF).toInt()).toByte()
        }
        return nonce
    }

    private fun aadFor(header: ByteArray, index: Long): ByteArray {
        val out = ByteArray(header.size + 4)
        System.arraycopy(header, 0, out, 0, header.size)
        out[header.size] = ((index ushr 24) and 0xFF).toInt().toByte()
        out[header.size + 1] = ((index ushr 16) and 0xFF).toInt().toByte()
        out[header.size + 2] = ((index ushr 8) and 0xFF).toInt().toByte()
        out[header.size + 3] = (index and 0xFF).toInt().toByte()
        return out
    }

    private fun gcmEncrypt(key: ByteArray, nonce: ByteArray, aad: ByteArray, plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(TAG_BITS, nonce))
        cipher.updateAAD(aad)
        return cipher.doFinal(plain)
    }

    private fun gcmDecrypt(key: ByteArray, nonce: ByteArray, aad: ByteArray, ct: ByteArray): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(TAG_BITS, nonce))
        cipher.updateAAD(aad)
        return cipher.doFinal(ct)
    }
}
