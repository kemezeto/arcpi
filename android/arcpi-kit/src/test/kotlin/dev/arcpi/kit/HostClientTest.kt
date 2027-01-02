package dev.arcpi.kit

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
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
                tr.decrypt(FrameCodec.readFrame(input)!!) // hello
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
            val eventDeferred = async(start = CoroutineStart.UNDISPATCHED) {
                withTimeout(3_000) { client.events.first() }
            }
            val welcome = client.pair(payload)
            assertEquals("Mock Host", welcome.host.name)
            assertEquals(serverVerifyCode, welcome.pairing?.verificationCode)

            val event = eventDeferred.await()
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

    @Test
    fun listsProfilesAndBrowsesRemoteFilesOverEncryptedChannel() = runBlocking {
        val hostKeys = NoiseKeyPair.generate()
        val deviceKeys = NoiseKeyPair.generate()
        val server = ServerSocket(0, 2, InetAddress.getByName("127.0.0.1"))
        val addr = "127.0.0.1:${server.localPort}"
        val serverThread = thread(start = true, isDaemon = true) {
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
                // hello & subscribe (decrypt both to keep Noise transport nonces aligned)
                tr.decrypt(FrameCodec.readFrame(input)!!)
                val welcome = ServerFrame.Welcome(
                    protocolVersion = 1,
                    host = HostInfo("Mock Host", "0.1.0"),
                )
                FrameCodec.writeFrame(
                    out,
                    tr.encrypt(ArcPiJson.encodeToString(ServerFrame.serializer(), welcome).toByteArray()),
                )
                tr.decrypt(FrameCodec.readFrame(input)!!)

                repeat(3) {
                    val req = ArcPiJson.decodeFromString(
                        ClientFrame.serializer(),
                        tr.decrypt(FrameCodec.readFrame(input)!!).toString(Charsets.UTF_8),
                    ) as ClientFrame.Request
                    val result = when (req.method) {
                        "profiles.list" -> ArcPiJson.parseToJsonElement(
                            """
                            {"profiles":[
                              {"id":"p1","kind":"gemini","name":"Gemini CLI","default_model":"gemini-2.5-pro","permission_mode":"manual","detected_version":"0.1.0"},
                              {"id":"p2","kind":"acp","name":"Custom ACP","permission_mode":"manual"}
                            ]}
                            """.trimIndent(),
                        )
                        "files.list" -> ArcPiJson.parseToJsonElement(
                            """
                            {"path":"/work/app","truncated":false,"entries":[
                              {"name":"src","path":"/work/app/src","is_dir":true,"size_bytes":0},
                              {"name":"README.md","path":"/work/app/README.md","is_dir":false,"size_bytes":42,"modified_at_ms":1700000000000}
                            ]}
                            """.trimIndent(),
                        )
                        "files.read" -> ArcPiJson.parseToJsonElement(
                            """
                            {"path":"/work/app/README.md","content":"# Hello ArcPi\n","size_bytes":14}
                            """.trimIndent(),
                        )
                        else -> throw AssertionError("unexpected method: ${req.method}")
                    }
                    val resp = ServerFrame.Response(id = req.id, ok = true, result = result)
                    FrameCodec.writeFrame(
                        out,
                        tr.encrypt(ArcPiJson.encodeToString(ServerFrame.serializer(), resp).toByteArray()),
                    )
                }
            }
        }

        val client = HostClient(deviceKeys = deviceKeys, deviceName = "JUnit Phone")
        try {
            client.connectPaired(
                addresses = listOf(addr),
                hostPublicKeyB64 = java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(hostKeys.publicKey),
            )
            val profiles = client.listProfiles()
            assertEquals(2, profiles.size)
            assertEquals("gemini", profiles[0].kind)
            assertEquals("Gemini CLI", profiles[0].name)
            assertEquals("0.1.0", profiles[0].detectedVersion)
            assertEquals("acp", profiles[1].kind)

            val files = client.listFiles(spaceId = "sp-1", path = "/work/app")
            assertEquals("/work/app", files.path)
            assertEquals(false, files.truncated)
            assertEquals(2, files.entries.size)
            assertTrue(files.entries[0].isDir)
            assertEquals("README.md", files.entries[1].name)
            assertEquals(42L, files.entries[1].sizeBytes)

            val preview = client.readFile(spaceId = "sp-1", path = "/work/app/README.md")
            assertEquals("/work/app/README.md", preview.path)
            assertEquals("# Hello ArcPi\n", preview.content)
            assertEquals(14L, preview.sizeBytes)
        } finally {
            client.close()
            serverThread.join(2_000)
            server.close()
        }
    }
}
