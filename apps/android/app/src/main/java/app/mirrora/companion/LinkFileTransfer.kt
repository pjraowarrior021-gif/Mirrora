package app.mirrora.companion

import org.json.JSONObject
import java.io.InputStream
import java.io.OutputStream
import java.security.MessageDigest
import java.util.Base64
import java.util.Locale

/**
 * Chunked, SHA-256-verified Link file transfer helper for Android.
 * Uses only caller-provided SAF / MediaStore streams (no broad storage permissions).
 */
object LinkFileTransfer {
    const val DEFAULT_CHUNK_SIZE = 64 * 1024

    data class OfferInfo(
        val id: String,
        val safeName: String,
        val size: Long,
        val mime: String,
        val sha256: String,
        val chunkSize: Int,
    )

    fun validateOffer(
        id: String,
        name: String,
        size: Long,
        mime: String,
        sha256: String,
        chunkSize: Int,
    ): OfferInfo {
        require(id.isNotBlank() && id.length <= 128 && id.none { it.isISOControl() }) {
            "Invalid transfer id."
        }
        val safeName = LinkProtocol.sanitizeTransferFilename(name)
            ?: throw IllegalArgumentException("Unsafe or empty filename.")
        val normSha = LinkProtocol.normalizeFingerprint(sha256)
            ?: throw IllegalArgumentException("Invalid SHA-256 digest.")
        require(size >= 0L) { "File size cannot be negative." }
        require(chunkSize in 1..LinkProtocol.MAX_FILE_CHUNK_BYTES) {
            "Chunk size out of bounds."
        }
        return OfferInfo(
            id = id.trim(),
            safeName = safeName,
            size = size,
            mime = mime.ifBlank { "application/octet-stream" },
            sha256 = normSha,
            chunkSize = chunkSize,
        )
    }

    fun fileOfferFrame(offer: OfferInfo): JSONObject = JSONObject().apply {
        put("type", "file_offer")
        put("id", offer.id)
        put("name", offer.safeName)
        put("size", offer.size)
        put("mime", offer.mime)
        put("sha256", offer.sha256.lowercase(Locale.US))
        put("chunk_size", offer.chunkSize)
    }

    fun fileAcceptFrame(id: String, resumeOffset: Long): JSONObject = JSONObject().apply {
        put("type", "file_accept")
        put("id", id)
        put("resume_offset", resumeOffset)
    }

    fun fileRejectFrame(id: String, reason: String): JSONObject = JSONObject().apply {
        put("type", "file_reject")
        put("id", id)
        put("reason", reason)
    }

    fun fileChunkFrame(id: String, offset: Long, bytes: ByteArray, length: Int): JSONObject {
        require(length in 1..LinkProtocol.MAX_FILE_CHUNK_BYTES) { "Chunk exceeds Link cap." }
        val encoded = Base64.getEncoder().encodeToString(bytes.copyOf(length))
        return JSONObject().apply {
            put("type", "file_chunk")
            put("id", id)
            put("offset", offset)
            put("data_b64", encoded)
        }
    }

    fun sha256Stream(input: InputStream): String {
        val md = MessageDigest.getInstance("SHA-256")
        val buf = ByteArray(64 * 1024)
        while (true) {
            val n = input.read(buf)
            if (n <= 0) break
            md.update(buf, 0, n)
        }
        return md.digest().joinToString("") { String.format(Locale.US, "%02x", it) }
    }

    fun decodeChunk(dataB64: String): ByteArray {
        val raw = Base64.getDecoder().decode(dataB64)
        require(raw.size <= LinkProtocol.MAX_FILE_CHUNK_BYTES) { "Chunk exceeds Link cap." }
        return raw
    }

    fun writeVerifiedChunks(
        out: OutputStream,
        expectedSize: Long,
        chunks: Sequence<Pair<Long, String>>,
    ): Long {
        var offset = 0L
        for ((chunkOffset, b64) in chunks) {
            require(chunkOffset == offset) { "Offset mismatch: expected $offset, got $chunkOffset." }
            val raw = decodeChunk(b64)
            require(offset + raw.size <= expectedSize) { "Chunk exceeds declared file size." }
            out.write(raw)
            offset += raw.size
        }
        out.flush()
        return offset
    }
}
