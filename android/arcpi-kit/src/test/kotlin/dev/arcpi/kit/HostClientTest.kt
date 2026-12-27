package dev.arcpi.kit

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.net.InetAddress
import java.net.ServerSocket
import kotlin.concurrent.thread

class HostClientTest {
    @Test
    fun pairsWithMockHostRunsRpcReceivesEventAndReconnects() = runBlocking {
        val hostKeys = NoiseKeyPair.generate()
        val deviceKeys = NoiseKeyPair.generate()
        val psk = ByteArray(32) { 0x42 }
        val server = ServerSocket(0, 4, InetAddress.getByName("127.0.0.1"))
        val addr = "127.0.0.1:${server.localPort}"
        val payload = PairingPayload.new(
            hostPublicKey = hostKeys.publicKey,
            hostName = "Mock Host",
            addresses = listOf(addr),
            secret = psk,
            expiresAtMs = System.currentTimeMillis() + 60_000,
        )
        var serverVerifyCode = ""
        val serverThread = thread(start = true, isDaemon = true) {
            // 1. 配对连接（Noise_IKpsk1）
            server.accept().use { sock ->
                val input = sock.getInputStream()
                val out = sock.getOutputStream()
                val hs = NoiseHandshake(
                    pattern = PAIRING_PATTERN,
                    initiator = false,
                    localStaticPrivate = hostKeys.privateKey,
                    psk = psk,
                )
                hs.readMessage(FrameCodec.readFrame(input)!!)
                FrameCodec.writeFrame(out, hs.writeMessage(ByteArray(0)))
                serverVerifyCode = deriveVerificationCode(hs.handshakeHash())
                val tr = hs.intoTransport()
                val hello = ArcPiJson.decodeFromString(
                    ClientFrame.serializer(),
                    tr.decrypt(FrameCodec.readFrame(input)!!).toString(Charsets.UTF_8),
                )
                assertTrue(hello is ClientFrame.Hello)
                val welcome = ServerFrame.Welcome(
                    protocolVersion = 1,
                    host = HostInfo("Mock Host", "0.1.0"),
                    pairing = PairingWelcome(serverVerifyCode),
                )
                FrameCodec.writeFrame(
                    out,
                    tr.encrypt(ArcPiJson.encodeToString(ServerFrame.serializer(), welcome).toByteArray()),
                )
                // Subscribe
                val sub = ArcPiJson.decodeFromString(
                    ClientFrame.serializer(),
                    tr.decrypt(FrameCodec.readFrame(input)!!).toString(Charsets.UTF_8),
                )
                assertTrue(sub is ClientFrame.Subscribe)
                // Push event
                val ev = ServerFrame.Event(
                    seq = 7,
                    envelope = buildJsonObject { put("session_id", "s1") },
                )
                FrameCodec.writeFrame(
                    out,
                    tr.encrypt(ArcPiJson.encodeToString(ServerFrame.serializer(), ev).toByteArray()),
                )
                // Handle host.ping RPC
                val req = ArcPiJson.decodeFromString(
                    ClientFrame.serializer(),
                    tr.decrypt(FrameCodec.readFrame(input)!!).toString(Charsets.UTF_8),
                ) as ClientFrame.Request
                val resp = ServerFrame.Response(
                    id = req.id,
                    ok = true,
                    result = buildJsonObject { put("pong", true) },
                )
                FrameCodec.writeFrame(
                    out,
                    tr.encrypt(ArcPiJson.encodeToString(ServerFrame.serializer(), resp).toByteArray()),
                )
            }
            // 2. 已配对重连（Noise_IK）
            server.accept().use { sock ->
                val input = sock.getInputStream()
                val out = sock.getOutputStream()
                val hs = NoiseHandshake(
                    pattern = PAIRED_PATTERN,
                    initiator = false,
                    localStaticPrivate = hostKeys.privateKey,
                )
                hs.readMessage(FrameCodec.readFrame(input)!!)
                FrameCodec.writeFrame(out, hs.writeMessage(ByteArray(0)))
                val tr = hs.intoTransport()
                FrameCodec.readFrame(input)!! // hello
                val welcome = ServerFrame.Welcome(
                    protocolVersion = 1,
                    host = HostInfo("Mock Host", "0.1.0"),
                )
                FrameCodec.writeFrame(
                    out,
                    tr.encrypt(ArcPiJson.encodeToString(ServerFrame.serializer(), welcome).toByteArray()),
                )
                val sub = ArcPiJson.decodeFromString(
                    ClientFrame.serializer(),
                    tr.decrypt(FrameCodec.readFrame(input)!!).toString(Charsets.UTF_8),
                ) as ClientFrame.Subscribe
                assertEquals(7L, sub.sinceSeq)
            }
        }

        val client = HostClient(deviceKeys = deviceKeys, deviceName = "JUnit Phone")
        try {
            val welcome = client.pair(payload)
            assertEquals("Mock Host", welcome.host.name)
            assertEquals(serverVerifyCode, welcome.pairing?.verificationCode)

            val event = withTimeout(3_000) { client.events.first() }
            assertEquals(7L, event.seq)
            assertEquals(7L, client.lastEventSeq)

            val ping = client.request("host.ping")
            assertEquals("true", ping.toString().contains("true").toString())
            client.close()

            val reWelcome = client.connectPaired(
                addresses = listOf(addr),
                hostPublicKeyB64 = payload.hostPublicKey,
                sinceSeq = client.lastEventSeq,
            )
            assertEquals("Mock Host", reWelcome.host.name)
            client.close()
        } finally {
            client.close()
            serverThread.join(2_000)
            server.close()
        }

        // Also verify fromAnyLink accepts web pairing URL
        val webLink = "http://$addr/#pair=${payload.toLink().removePrefix(PAIRING_LINK_PREFIX)}"
        val parsed = PairingPayload.fromAnyLink(webLink)
        assertEquals(payload.hostName, parsed.hostName)
        assertEquals(payload.hostPublicKey, parsed.hostPublicKey)
    }

    @Test
    fun prioritizeAddressesOrdersLanBeforeTailscaleAndLoopback() {
        val raw = listOf(
            "127.0.0.1:4567",
            "100.88.12.34:4567",
            "203.0.113.10:4567",
            "192.168.1.25:4567",
            "100.88.12.34:4567",
            "10.0.0.8:4567",
        )
        val sorted = HostClient.prioritizeAddresses(raw)
        assertEquals(
            listOf(
                "192.168.1.25:4567",
                "10.0.0.8:4567",
                "100.88.12.34:4567",
                "203.0.113.10:4567",
                "127.0.0.1:4567",
            ),
            sorted,
        )
        assertEquals("局域网", HostClient.classifyAddressTransport("192.168.1.25:4567"))
        assertEquals("Tailscale", HostClient.classifyAddressTransport("100.88.12.34:4567"))
        assertEquals("本机", HostClient.classifyAddressTransport("127.0.0.1:4567"))
    }
}
