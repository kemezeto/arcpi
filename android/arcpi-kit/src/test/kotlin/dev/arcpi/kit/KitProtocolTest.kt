package dev.arcpi.kit

import kotlinx.serialization.decodeFromString
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream

class KitProtocolTest {
    private fun fixtureText(name: String): String =
        javaClass.getResourceAsStream("/$name")?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }
            ?: error("missing test fixture /$name")

    @Test
    fun pairingVectorsMatchConstantsAndVerification() {
        val root = Json.parseToJsonElement(fixtureText("pairing-vectors.json")).jsonObject
        assertEquals(PAIRING_LINK_PREFIX, root["link_prefix"]!!.jsonPrimitive.content)
        assertEquals(PAIRING_PAYLOAD_VERSION, root["payload_version"]!!.jsonPrimitive.int)
        assertEquals(SHORT_CODE_ALPHABET, root["short_code_alphabet"]!!.jsonPrimitive.content)
        assertEquals(SHORT_CODE_LENGTH, root["short_code_length"]!!.jsonPrimitive.int)
        assertEquals(SHORT_CODE_TTL_MS, root["short_code_ttl_ms"]!!.jsonPrimitive.long)
        assertEquals(SHORT_CODE_MAX_ATTEMPTS, root["short_code_max_attempts"]!!.jsonPrimitive.int)
        val vectors = root["verification_code"]!!.jsonArray
        assertEquals(2, vectors.size)
        for (vector in vectors) {
            val obj = vector.jsonObject
            val hashHex = obj["handshake_hash"]!!.jsonPrimitive.content
            val hash = hashHex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
            assertEquals(obj["code"]!!.jsonPrimitive.content, deriveVerificationCode(hash))
        }
    }

    @Test
    fun pairingPayloadLinkRoundtripAndValidation() {
        val hostKey = ByteArray(32) { (0x10 + it).toByte() }
        val secret = ByteArray(32) { (0x40 + it).toByte() }
        val payload = PairingPayload.new(
            hostPublicKey = hostKey,
            hostName = "ArcPi Desktop",
            addresses = listOf("192.168.1.10:4567", "127.0.0.1:4567"),
            secret = secret,
            expiresAtMs = 1_800_000_000_000L,
        )
        val link = payload.toLink()
        assertTrue(link.startsWith(PAIRING_LINK_PREFIX))
        val decoded = PairingPayload.fromLink(link)
        assertEquals(payload, decoded)
        assertArrayEquals(hostKey, decoded.hostPublicKeyBytes())
        assertArrayEquals(secret, decoded.secretBytes())
        assertFalse(decoded.isExpired(1_799_999_999_999L))
        assertTrue(decoded.isExpired(1_800_000_000_000L))

        assertThrows(PairingException::class.java) { PairingPayload.fromLink("https://example.com/#abc") }
        assertThrows(PairingException::class.java) { PairingPayload.fromLink("arcpi://pair#not-base64!") }
        assertThrows(PairingException::class.java) {
            PairingPayload.new(ByteArray(31), "Host", listOf("a:1"), secret, 1_000L)
        }
        assertThrows(PairingException::class.java) {
            PairingPayload.new(hostKey, "Host", emptyList(), secret, 1_000L)
        }
        assertThrows(PairingException::class.java) {
            PairingPayload.new(hostKey, "Host", listOf("a:1"), secret, 0L)
        }
        val badVersion = payload.copy(version = 2)
        assertThrows(PairingException::class.java) { badVersion.validate() }
        val badSecret = payload.copy(secret = payload.secret.dropLast(1))
        assertThrows(PairingException::class.java) { badSecret.validate() }
        assertThrows(PairingException::class.java) { deriveVerificationCode(byteArrayOf(1, 2, 3)) }
    }

    @Test
    fun shortCodeNormalizationMatchesRustRules() {
        assertEquals("K7M9-P4X2", normalizeShortCode("k7m9-p4x2"))
        assertEquals("K7M9-P4X2", normalizeShortCode(" k7m9 p4x2 "))
        assertEquals("K7M9-P4X2", normalizeShortCode("K7M9\u2013P4X2"))
        assertNull(normalizeShortCode("0000-0000"))
        assertNull(normalizeShortCode("K7M9-P4X"))
        assertNull(normalizeShortCode("K7M9_P4X2"))
        assertNull(normalizeShortCode("K7M9-P4X2A"))
        assertNull(normalizeShortCode("K7M9-P4XÉ"))
    }

    @Test
    fun frameCodecRoundtripAndRejections() {
        val payload = "arcpi-frame-test".toByteArray(Charsets.UTF_8)
        val out = ByteArrayOutputStream()
        FrameCodec.writeFrame(out, payload)
        val encoded = out.toByteArray()
        assertEquals(payload.size, ((encoded[0].toInt() and 0xFF) shl 8) or (encoded[1].toInt() and 0xFF))
        assertArrayEquals(payload, FrameCodec.readFrame(ByteArrayInputStream(encoded)))
        assertNull(FrameCodec.readFrame(ByteArrayInputStream(ByteArray(0))))
        assertThrows(FrameException::class.java) { FrameCodec.encodeFrame(ByteArray(0)) }
        assertThrows(FrameException::class.java) { FrameCodec.encodeFrame(ByteArray(FrameCodec.MAX_FRAME_LEN + 1)) }
        assertArrayEquals(
            ByteArray(FrameCodec.MAX_FRAME_LEN) { 7 },
            FrameCodec.readFrame(ByteArrayInputStream(FrameCodec.encodeFrame(ByteArray(FrameCodec.MAX_FRAME_LEN) { 7 }))),
        )
        assertThrows(FrameException::class.java) { FrameCodec.readFrame(ByteArrayInputStream(byteArrayOf(0, 0))) }
        assertThrows(FrameException::class.java) { FrameCodec.readFrame(ByteArrayInputStream(byteArrayOf(0))) }
        assertThrows(FrameException::class.java) { FrameCodec.readFrame(ByteArrayInputStream(byteArrayOf(0, 5, 1, 2))) }
    }

    @Test
    fun protocolFramesRoundtripJsonShapes() {
        val hello = ClientFrame.Hello(
            protocolMin = MIN_PROTOCOL_VERSION,
            protocolMax = PROTOCOL_VERSION,
            client = ClientInfo("ArcPi Android", "0.1.0", "android"),
            deviceName = "Pixel 9",
        )
        val helloText = ArcPiJson.encodeToString(ClientFrame.serializer(), hello)
        val helloJson = Json.parseToJsonElement(helloText).jsonObject
        assertEquals("hello", helloJson["type"]!!.jsonPrimitive.content)
        assertEquals(1, helloJson["protocol_min"]!!.jsonPrimitive.int)
        assertEquals("Pixel 9", helloJson["device_name"]!!.jsonPrimitive.content)
        assertEquals(hello, ArcPiJson.decodeFromString(ClientFrame.serializer(), helloText))

        val request = ClientFrame.Request(7, "host.ping", buildJsonObject { put("nonce", 42) })
        val requestJson = Json.parseToJsonElement(
            ArcPiJson.encodeToString(ClientFrame.serializer(), request),
        ).jsonObject
        assertEquals("request", requestJson["type"]!!.jsonPrimitive.content)
        assertEquals(request, ArcPiJson.decodeFromString(ClientFrame.serializer(), requestJson.toString()))

        val subscribe = ClientFrame.Subscribe(sinceSeq = 11, sessionIds = listOf("session-1"))
        assertEquals(
            subscribe,
            ArcPiJson.decodeFromString(
                ClientFrame.serializer(),
                ArcPiJson.encodeToString(ClientFrame.serializer(), subscribe),
            ),
        )
        val ping = ClientFrame.Ping(9)
        assertEquals(
            "ping",
            Json.parseToJsonElement(ArcPiJson.encodeToString(ClientFrame.serializer(), ping))
                .jsonObject["type"]!!.jsonPrimitive.content,
        )
        assertEquals(
            ping,
            ArcPiJson.decodeFromString(
                ClientFrame.serializer(),
                ArcPiJson.encodeToString(ClientFrame.serializer(), ping),
            ),
        )

        val welcome = ServerFrame.Welcome(
            protocolVersion = PROTOCOL_VERSION,
            host = HostInfo("ArcPi Desktop", "0.1.0"),
            directAddresses = listOf("127.0.0.1:4567"),
            pairing = PairingWelcome("003906"),
        )
        val welcomeText = ArcPiJson.encodeToString(ServerFrame.serializer(), welcome)
        val welcomeJson = Json.parseToJsonElement(welcomeText).jsonObject
        assertEquals("welcome", welcomeJson["type"]!!.jsonPrimitive.content)
        assertEquals(
            "003906",
            welcomeJson["pairing"]!!.jsonObject["verification_code"]!!.jsonPrimitive.content,
        )
        assertEquals(welcome, ArcPiJson.decodeFromString(ServerFrame.serializer(), welcomeText))

        val closing = ServerFrame.Closing("pairing_rejected")
        assertEquals(
            closing,
            ArcPiJson.decodeFromString(
                ServerFrame.serializer(),
                ArcPiJson.encodeToString(ServerFrame.serializer(), closing),
            ),
        )
        val pong = ServerFrame.Pong(9)
        assertEquals(
            pong,
            ArcPiJson.decodeFromString(
                ServerFrame.serializer(),
                ArcPiJson.encodeToString(ServerFrame.serializer(), pong),
            ),
        )
    }
}

class NoiseVectorTest {
    private fun fixtureText(name: String): String =
        javaClass.getResourceAsStream("/$name")?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }
            ?: error("missing test fixture /$name")

    private fun hexBytes(hex: String): ByteArray =
        hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    @Test
    fun noiseVectorsMatchKotlinImplementation() {
        val root = Json.parseToJsonElement(fixtureText("noise-vectors.json")).jsonObject
        assertEquals(CHANNEL_PROLOGUE, hexBytes(root["prologue"]!!.jsonPrimitive.content).toString(Charsets.US_ASCII))
        val vectors = root["vectors"]!!.jsonArray
        assertEquals(2, vectors.size)
        for (vectorElement in vectors) {
            val vector = vectorElement.jsonObject
            val pattern = vector["protocol_name"]!!.jsonPrimitive.content
            val psk = vector["psk"]?.takeIf { it !is kotlinx.serialization.json.JsonNull }?.jsonPrimitive?.content?.let(::hexBytes)
            val initStatic = hexBytes(vector["init_static"]!!.jsonPrimitive.content)
            val initStaticPublic = hexBytes(vector["init_static_public"]!!.jsonPrimitive.content)
            val initEphemeral = hexBytes(vector["init_ephemeral"]!!.jsonPrimitive.content)
            val respStatic = hexBytes(vector["resp_static"]!!.jsonPrimitive.content)
            val respStaticPublic = hexBytes(vector["resp_static_public"]!!.jsonPrimitive.content)
            val respEphemeral = hexBytes(vector["resp_ephemeral"]!!.jsonPrimitive.content)

            val initiator = NoiseHandshake(
                pattern = pattern,
                initiator = true,
                localStaticPrivate = initStatic,
                remoteStaticPublic = respStaticPublic,
                psk = psk,
                ephemeralPrivate = initEphemeral,
            )
            val responder = NoiseHandshake(
                pattern = pattern,
                initiator = false,
                localStaticPrivate = respStatic,
                remoteStaticPublic = null,
                psk = psk,
                ephemeralPrivate = respEphemeral,
            )
            val messages = vector["messages"]!!.jsonArray
            val msg0 = initiator.writeMessage(ByteArray(0))
            assertArrayEquals(hexBytes(messages[0].jsonObject["ciphertext"]!!.jsonPrimitive.content), msg0)
            assertTrue(responder.readMessage(msg0).isEmpty())
            assertArrayEquals(initStaticPublic, responder.remoteStaticPublic())
            val msg1 = responder.writeMessage(ByteArray(0))
            assertArrayEquals(hexBytes(messages[1].jsonObject["ciphertext"]!!.jsonPrimitive.content), msg1)
            assertTrue(initiator.readMessage(msg1).isEmpty())
            assertArrayEquals(respStaticPublic, initiator.remoteStaticPublic())

            val expectedHash = hexBytes(vector["handshake_hash"]!!.jsonPrimitive.content)
            assertArrayEquals(expectedHash, initiator.handshakeHash())
            assertArrayEquals(expectedHash, responder.handshakeHash())
            assertEquals(
                deriveVerificationCode(expectedHash),
                deriveVerificationCode(initiator.handshakeHash()),
            )

            val transport = vector["transport"]!!.jsonArray
            val initTransport = initiator.intoTransport()
            val respTransport = responder.intoTransport()
            val t1Payload = hexBytes(transport[0].jsonObject["payload"]!!.jsonPrimitive.content)
            val t1Cipher = initTransport.encrypt(t1Payload)
            assertArrayEquals(hexBytes(transport[0].jsonObject["ciphertext"]!!.jsonPrimitive.content), t1Cipher)
            assertArrayEquals(t1Payload, respTransport.decrypt(t1Cipher))
            val t2Payload = hexBytes(transport[1].jsonObject["payload"]!!.jsonPrimitive.content)
            val t2Cipher = respTransport.encrypt(t2Payload)
            assertArrayEquals(hexBytes(transport[1].jsonObject["ciphertext"]!!.jsonPrimitive.content), t2Cipher)
            assertArrayEquals(t2Payload, initTransport.decrypt(t2Cipher))
        }
    }

    @Test
    fun noiseRandomHandshakeRoundtripAndWrongPskRejected() {
        val host = NoiseKeyPair.generate()
        val device = NoiseKeyPair.generate()
        val psk = ByteArray(32) { 0x5A }
        val initiator = NoiseHandshake(
            PAIRING_PATTERN,
            initiator = true,
            localStaticPrivate = device.privateKey,
            remoteStaticPublic = host.publicKey,
            psk = psk,
        )
        val responder = NoiseHandshake(
            PAIRING_PATTERN,
            initiator = false,
            localStaticPrivate = host.privateKey,
            remoteStaticPublic = null,
            psk = psk,
        )
        val msg0 = initiator.writeMessage(ByteArray(0))
        responder.readMessage(msg0)
        val msg1 = responder.writeMessage(ByteArray(0))
        initiator.readMessage(msg1)
        assertArrayEquals(initiator.handshakeHash(), responder.handshakeHash())
        val initTransport = initiator.intoTransport()
        val respTransport = responder.intoTransport()
        val cipher = initTransport.encrypt("hello arcpi".toByteArray())
        assertArrayEquals("hello arcpi".toByteArray(), respTransport.decrypt(cipher))
        assertThrows(NoiseException::class.java) { respTransport.decrypt(cipher) }

        val badInitiator = NoiseHandshake(
            PAIRING_PATTERN,
            initiator = true,
            localStaticPrivate = device.privateKey,
            remoteStaticPublic = host.publicKey,
            psk = ByteArray(32) { 0x5B },
        )
        val freshResponder = NoiseHandshake(
            PAIRING_PATTERN,
            initiator = false,
            localStaticPrivate = host.privateKey,
            remoteStaticPublic = null,
            psk = psk,
        )
        val badMsg0 = badInitiator.writeMessage(ByteArray(0))
        assertThrows(NoiseException::class.java) { freshResponder.readMessage(badMsg0) }
    }
}
