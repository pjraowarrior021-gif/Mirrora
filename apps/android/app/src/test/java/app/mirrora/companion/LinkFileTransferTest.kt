package app.mirrora.companion

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.util.Base64

class LinkFileTransferTest {

    @Test
    fun validatesAndSanitizesOffer() {
        val sha = "a".repeat(64)
        val offer = LinkFileTransfer.validateOffer("id-1", "../../secret.pdf", 123, "application/pdf", sha, 65536)
        assertEquals("secret.pdf", offer.safeName)
        assertEquals(65536, offer.chunkSize)
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsOversizedChunkInOffer() {
        LinkFileTransfer.validateOffer("id-1", "a.bin", 10, "", "a".repeat(64), LinkProtocol.MAX_FILE_CHUNK_BYTES + 1)
    }

    @Test
    fun streamsAndVerifiesChunksAndSha256() {
        val payload = "MIRRORA chunked Link transfer verification payload".toByteArray(Charsets.UTF_8)
        val expectedSha = LinkFileTransfer.sha256Stream(ByteArrayInputStream(payload))
        val c1 = Base64.getEncoder().encodeToString(payload.copyOfRange(0, 20))
        val c2 = Base64.getEncoder().encodeToString(payload.copyOfRange(20, payload.size))

        val out = ByteArrayOutputStream()
        val written = LinkFileTransfer.writeVerifiedChunks(
            out,
            payload.size.toLong(),
            sequenceOf(0L to c1, 20L to c2),
        )
        assertEquals(payload.size.toLong(), written)
        assertTrue(payload.contentEquals(out.toByteArray()))
        assertEquals(expectedSha, LinkFileTransfer.sha256Stream(ByteArrayInputStream(out.toByteArray())))
    }
}
