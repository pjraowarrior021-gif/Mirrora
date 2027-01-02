package app.mirrora.companion

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

class LinkProtocolTest {

    private val validFp = "ab".repeat(32)

    @Test
    fun pairingUriParsesValidQrPayload() {
        val uri = "mirrora://pair?v=1&host=192.168.1.42&port=45823&code=042917&token=abcDEF_-123&fp=$validFp&device_id=dev-1&name=PJ%27s+Laptop"
        val p = LinkProtocol.parsePairingUri(uri)
        assertEquals(1, p.version)
        assertEquals("192.168.1.42", p.host)
        assertEquals(45823, p.port)
        assertEquals("042917", p.code)
        assertEquals("abcDEF_-123", p.token)
        assertEquals(validFp, p.expectedFingerprint)
        assertEquals("dev-1", p.deviceId)
        assertEquals("PJ's Laptop", p.name)

        // Exact desktop Connectivity.tsx universal HTTPS fragment wrapper (#pair?u=...)
        val encoded = java.net.URLEncoder.encode(uri, "UTF-8")
        val universal = "https://pjraowarrior021-gif.github.io/mirrora/#pair?u=$encoded"
        val pWrapped = LinkProtocol.parsePairingUri(universal)
        assertEquals(p, pWrapped)

        // Direct fragment wrapper (#mirrora://pair?...)
        val directFrag = "https://pjraowarrior021-gif.github.io/mirrora/#$uri"
        assertEquals(p, LinkProtocol.parsePairingUri(directFrag))
    }

    @Test
    fun pairingUriRejectsInvalidSchemesVersionsAndFields() {
        val invalid = listOf(
            "",
            "https://example.com/pair?v=1",
            "mirrora://other?v=1",
            "mirrora://pair?v=2&host=192.168.1.1&port=45823&code=123456&fp=$validFp&device_id=d1",
            "mirrora://pair?v=1&host=192.168.1.1&port=0&code=123456&fp=$validFp&device_id=d1",
            "mirrora://pair?v=1&host=192.168.1.1&port=70000&code=123456&fp=$validFp&device_id=d1",
            "mirrora://pair?v=1&host=192.168.1.1&port=45823&code=12345&fp=$validFp&device_id=d1",
            "mirrora://pair?v=1&host=192.168.1.1&port=45823&code=12ab56&fp=$validFp&device_id=d1",
            "mirrora://pair?v=1&host=192.168.1.1&port=45823&code=123456&fp=short&device_id=d1",
            "mirrora://pair?v=1&host=192.168.1.1&port=45823&code=123456&fp=$validFp",
            "mirrora://pair?v=1&host=192.168.1.1/evil&port=45823&code=123456&fp=$validFp&device_id=d1",
            "mirrora://pair?" + "a".repeat(5000),
        )
        for (raw in invalid) {
            var failed = false
            try {
                LinkProtocol.parsePairingUri(raw)
            } catch (_: IllegalArgumentException) {
                failed = true
            }
            assertTrue("Expected rejection for: $raw", failed)
        }
    }

    @Test
    fun lanGuardAllowsOnlyLocalAddresses() {
        val allowed = listOf(
            "127.0.0.1",
            "10.0.0.5",
            "172.16.4.12",
            "172.31.255.1",
            "192.168.1.45",
            "169.254.10.2",
            "::1",
            "fe80::1",
            "fd12:3456:789a::1",
            "::ffff:192.168.1.10",
            "::ffff:127.0.0.1",
        )
        for (ip in allowed) {
            assertTrue("Expected allowed: $ip", LinkProtocol.isLocalIp(InetAddress.getByName(ip)))
        }

        val blocked = listOf(
            "8.8.8.8",
            "1.1.1.1",
            "203.0.113.5",
            "172.32.0.1",
            "198.51.100.7",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        )
        for (ip in blocked) {
            assertFalse("Expected blocked: $ip", LinkProtocol.isLocalIp(InetAddress.getByName(ip)))
        }

        assertTrue(LinkProtocol.isLocalHostOrIpLiteral("localhost"))
        assertTrue(LinkProtocol.isLocalHostOrIpLiteral("studio-pc.local"))
        assertTrue(LinkProtocol.isLocalHostOrIpLiteral("192.168.0.12"))
        assertFalse(LinkProtocol.isLocalHostOrIpLiteral("8.8.8.8"))
        assertFalse(LinkProtocol.isLocalHostOrIpLiteral("example.com"))
    }

    @Test
    fun fingerprintNormalizationFormattingAndConstantTimeCompare() {
        val formatted = LinkProtocol.formatFingerprint(validFp)
        assertEquals(79, formatted.length)
        assertTrue(formatted.contains(':'))
        assertEquals(validFp, LinkProtocol.normalizeFingerprint(formatted))
        assertNull(LinkProtocol.normalizeFingerprint("not-hex"))
        assertEquals("ABABABAB…ABABABAB", LinkProtocol.shortFingerprint(validFp))

        assertTrue(LinkProtocol.constantTimeEquals(byteArrayOf(1, 2, 3), byteArrayOf(1, 2, 3)))
        assertFalse(LinkProtocol.constantTimeEquals(byteArrayOf(1, 2, 3), byteArrayOf(1, 2, 4)))
        assertFalse(LinkProtocol.constantTimeEquals(byteArrayOf(1, 2), byteArrayOf(1, 2, 3)))
    }

    @Test
    fun framesRoundTripAndRejectInvalidLengths() {
        val outBytes = ByteArrayOutputStream()
        val out = DataOutputStream(outBytes)
        val msg = LinkProtocol.helloFrame("android-1", "Pixel 9", validFp)
        LinkProtocol.writeFrame(out, msg)

        val decoded = LinkProtocol.readFrame(DataInputStream(ByteArrayInputStream(outBytes.toByteArray())))
        val parsed = LinkProtocol.parseIncomingMessage(decoded)
        assertTrue(parsed is LinkProtocol.IncomingMessage.Hello)
        parsed as LinkProtocol.IncomingMessage.Hello
        assertEquals("android-1", parsed.deviceId)
        assertEquals("Pixel 9", parsed.name)
        assertEquals("android", parsed.platform)
        assertEquals(validFp, parsed.fingerprint)
        assertEquals(1, parsed.protocol)

        // Reject zero & oversized lengths
        for (badLen in listOf(0, -1, LinkProtocol.MAX_FRAME_BYTES + 1)) {
            val bad = ByteArrayOutputStream()
            DataOutputStream(bad).writeInt(badLen)
            var threw = false
            try {
                LinkProtocol.readFrame(DataInputStream(ByteArrayInputStream(bad.toByteArray())))
            } catch (_: IOException) {
                threw = true
            }
            assertTrue("Expected IOException for length $badLen", threw)
        }
    }

    @Test
    fun parsesAllProtocolMessages() {
        val pr = LinkProtocol.parseIncomingMessage(
            JSONObject()
                .put("type", "pair_response")
                .put("ok", true)
                .put("error", JSONObject.NULL)
                .put("device_id", "win-1")
                .put("name", "Desktop")
                .put("platform", "windows")
                .put("fingerprint", validFp.uppercase()),
        ) as LinkProtocol.IncomingMessage.PairResponse
        assertTrue(pr.ok)
        assertNull(pr.error)
        assertEquals(validFp, pr.fingerprint)

        val ping = LinkProtocol.parseIncomingMessage(LinkProtocol.pingFrame(42L)) as LinkProtocol.IncomingMessage.Ping
        assertEquals(42L, ping.nonce)

        val pong = LinkProtocol.parseIncomingMessage(LinkProtocol.pongFrame(42L)) as LinkProtocol.IncomingMessage.Pong
        assertEquals(42L, pong.nonce)

        val clip = LinkProtocol.parseIncomingMessage(LinkProtocol.clipboardFrame("Hello 世界")) as LinkProtocol.IncomingMessage.Clipboard
        assertEquals("Hello 世界", clip.text)
        assertEquals("text/plain", clip.mime)

        val ack = LinkProtocol.parseIncomingMessage(LinkProtocol.clipboardAckFrame(false, "disabled")) as LinkProtocol.IncomingMessage.ClipboardAck
        assertFalse(ack.ok)
        assertEquals("disabled", ack.error)

        val disc = LinkProtocol.parseIncomingMessage(LinkProtocol.disconnectFrame("bye")) as LinkProtocol.IncomingMessage.Disconnect
        assertEquals("bye", disc.reason)
    }

    @Test(expected = IllegalArgumentException::class)
    fun clipboardRejectsEmpty() {
        LinkProtocol.clipboardFrame("")
    }

    @Test(expected = IllegalArgumentException::class)
    fun clipboardRejectsNullByte() {
        LinkProtocol.clipboardFrame("hello\u0000world")
    }

    @Test(expected = IllegalArgumentException::class)
    fun clipboardRejectsOversizedUtf8() {
        LinkProtocol.clipboardFrame("a".repeat(LinkProtocol.MAX_CLIPBOARD_BYTES + 1))
    }

    @Test
    fun discoveryBeaconParsesAndValidates() {
        val json = JSONObject()
            .put("v", 1)
            .put("deviceId", "pc-1")
            .put("name", "Studio PC")
            .put("platform", "windows")
            .put("kind", "windows_pc")
            .put("port", 45823)
            .put("fingerprint", validFp)
            .toString()
        val peer = LinkProtocol.parseDiscoveryBeacon(json, "192.168.1.10")
        assertNotNull(peer)
        assertEquals("Studio PC", peer!!.name)
        assertEquals("192.168.1.10", peer.address)

        // Wrong version / invalid fp must be dropped
        assertNull(LinkProtocol.parseDiscoveryBeacon(json.replace("\"v\":1", "\"v\":2"), "192.168.1.10"))
        assertNull(LinkProtocol.parseDiscoveryBeacon("not-json", "192.168.1.10"))
    }

    @Test
    fun udpLoopbackDiscoveryFindsMockResponderAndExcludesSelf() {
        val responder = DatagramSocket(0, InetAddress.getByName("127.0.0.1"))
        val port = responder.localPort
        val exec = Executors.newSingleThreadExecutor()
        val beaconJson = JSONObject()
            .put("v", 1)
            .put("deviceId", "mock-win-pc")
            .put("name", "Mock Windows PC")
            .put("platform", "windows")
            .put("kind", "windows_pc")
            .put("port", 45823)
            .put("fingerprint", validFp)
            .toString()
            .toByteArray(Charsets.UTF_8)

        exec.execute {
            responder.soTimeout = 3000
            val buf = ByteArray(512)
            repeat(2) {
                try {
                    val pkt = DatagramPacket(buf, buf.size)
                    responder.receive(pkt)
                    val msg = String(pkt.data, pkt.offset, pkt.length, Charsets.UTF_8)
                    if (msg == LinkProtocol.DISCOVERY_MAGIC) {
                        responder.send(DatagramPacket(beaconJson, beaconJson.size, pkt.address, pkt.port))
                    }
                } catch (_: Exception) {
                }
            }
        }

        try {
            val found = MirroraLinkClient.discoverPeers(port = port, timeoutMs = 400, excludeDeviceId = "android-me")
            assertEquals(1, found.size)
            assertEquals("Mock Windows PC", found[0].name)
            assertEquals("mock-win-pc", found[0].deviceId)

            val excluded = MirroraLinkClient.discoverPeers(port = port, timeoutMs = 300, excludeDeviceId = "mock-win-pc")
            assertTrue(excluded.isEmpty())
        } finally {
            responder.close()
            exec.shutdownNow()
            exec.awaitTermination(1, TimeUnit.SECONDS)
        }
    }

    @Test
    fun sharedProtocolVectorsAndCapabilityNegotiation() {
        val candidates = listOf(
            java.io.File("../../crates/mirrora-net/tests/protocol_vectors.json"),
            java.io.File("../../../crates/mirrora-net/tests/protocol_vectors.json"),
        )
        val vectorFile = candidates.firstOrNull { it.isFile }
        assertNotNull("protocol_vectors.json should exist", vectorFile)
        val root = JSONObject(vectorFile!!.readText(Charsets.UTF_8))

        val vectors = root.getJSONArray("vectors")
        for (i in 0 until vectors.length()) {
            val v = vectors.getJSONObject(i)
            val name = v.getString("name")
            val json = JSONObject(v.getString("json"))
            val parsed = LinkProtocol.parseIncomingMessage(json)
            assertFalse("Vector $name parsed as Unknown", parsed is LinkProtocol.IncomingMessage.Unknown)
            if (v.has("expected_capabilities")) {
                val arr = v.getJSONArray("expected_capabilities")
                val expected = (0 until arr.length()).map { arr.getString(it) }
                parsed as LinkProtocol.IncomingMessage.Hello
                assertEquals(name, expected, parsed.capabilities)
            }
        }

        val filenames = root.getJSONArray("filename_sanitization")
        for (i in 0 until filenames.length()) {
            val c = filenames.getJSONObject(i)
            val input = c.getString("input")
            val expected = if (c.isNull("expected")) null else c.getString("expected")
            assertEquals("filename $input", expected, LinkProtocol.sanitizeTransferFilename(input))
        }

        assertEquals(
            listOf("clipboard"),
            LinkProtocol.negotiateCapabilities(LinkProtocol.ANDROID_CAPABILITIES, emptyList()),
        )
        assertEquals(
            listOf("clipboard", "file_transfer"),
            LinkProtocol.negotiateCapabilities(
                LinkProtocol.ANDROID_CAPABILITIES,
                listOf("clipboard", "file_transfer", "unknown_future"),
            ),
        )
    }

    @Test
    fun validateHostStripsPortAndRejectsBadInput() {
        assertEquals("192.168.0.107", LinkProtocol.validateHost("192.168.0.107"))
        assertEquals("192.168.0.107", LinkProtocol.validateHost(" 192.168.0.107:45823 "))
        assertEquals("studio-pc.local", LinkProtocol.validateHost("studio-pc.local:45823"))
        assertEquals("fe80::1", LinkProtocol.validateHost("[fe80::1]"))
        for (bad in listOf("", "192.168.0.107/path", "bad host")) {
            var threw = false
            try {
                LinkProtocol.validateHost(bad)
            } catch (_: IllegalArgumentException) {
                threw = true
            }
            assertTrue("Expected rejection for host '$bad'", threw)
        }
    }
}
