package dev.arcpi.kit

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.Closeable
import java.io.InputStream
import java.io.OutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

class HostRpcException(val code: String, override val message: String) : Exception(message)

/**
 * 端到端加密直连客户端（TCP + 2 字节大端帧 + Noise `IK` / `IKpsk1`）。
 */
class HostClient(
    private val deviceKeys: NoiseKeyPair,
    private val deviceName: String = "ArcPi Android",
    private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
) : Closeable {
    private val _state = MutableStateFlow<HostClientState>(HostClientState.Disconnected)
    val state: StateFlow<HostClientState> = _state.asStateFlow()

    private val _events = MutableSharedFlow<ServerFrame.Event>(
        extraBufferCapacity = 128,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )
    val events: SharedFlow<ServerFrame.Event> = _events.asSharedFlow()

    private val nextRequestId = AtomicLong(1)
    private val nextPingSeq = AtomicLong(1)
    private val pending = ConcurrentHashMap<Long, CompletableDeferred<ServerFrame.Response>>()
    private val writeLock = Any()

    @Volatile
    private var socket: Socket? = null

    @Volatile
    private var output: OutputStream? = null

    @Volatile
    private var transport: NoiseTransport? = null

    @Volatile
    var lastEventSeq: Long = 0L
        private set

    private var readJob: Job? = null
    private var pingJob: Job? = null

    /**
     * 使用一次性配对载荷发起 `Noise_IKpsk1` 配对，并在桌面端确认后进入已连接态。
     */
    suspend fun pair(
        payload: PairingPayload,
        sinceSeq: Long? = null,
        connectTimeoutMs: Int = 5_000,
    ): ServerFrame.Welcome = connectInternal(
        addresses = payload.addresses,
        hostPublicKey = payload.hostPublicKeyBytes(),
        hostNameHint = payload.hostName,
        psk = payload.secretBytes(),
        sinceSeq = sinceSeq,
        connectTimeoutMs = connectTimeoutMs,
    )

    /**
     * 使用已配对设备密钥发起 `Noise_IK` 直连重连。
     */
    suspend fun connectPaired(
        addresses: List<String>,
        hostPublicKeyB64: String,
        hostNameHint: String = "ArcPi",
        sinceSeq: Long? = null,
        connectTimeoutMs: Int = 5_000,
    ): ServerFrame.Welcome {
        val pubBytes = Base64.getUrlDecoder().decode(hostPublicKeyB64.trim())
        return connectInternal(
            addresses = addresses,
            hostPublicKey = pubBytes,
            hostNameHint = hostNameHint,
            psk = null,
            sinceSeq = sinceSeq,
            connectTimeoutMs = connectTimeoutMs,
        )
    }

    private suspend fun connectInternal(
        addresses: List<String>,
        hostPublicKey: ByteArray,
        hostNameHint: String,
        psk: ByteArray?,
        sinceSeq: Long?,
        connectTimeoutMs: Int,
    ): ServerFrame.Welcome = withContext(Dispatchers.IO) {
        close()
        _state.value = HostClientState.Connecting
        val (sock, chosenAddr) = dialFirstReachable(addresses, connectTimeoutMs)
            ?: throw HostRpcException("CONNECT_FAILED", "无法连接到电脑地址：${addresses.joinToString()}")

        try {
            sock.soTimeout = if (psk != null) 125_000 else 15_000
            sock.tcpNoDelay = true
            val input = sock.getInputStream()
            val out = sock.getOutputStream()

            val pattern = if (psk != null) PAIRING_PATTERN else PAIRED_PATTERN
            val hs = NoiseHandshake(
                pattern = pattern,
                initiator = true,
                localStaticPrivate = deviceKeys.privateKey,
                remoteStaticPublic = hostPublicKey,
                psk = psk,
            )
            FrameCodec.writeFrame(out, hs.writeMessage(ByteArray(0)))
            val msg2 = FrameCodec.readFrame(input)
                ?: throw HostRpcException("HANDSHAKE_CLOSED", "服务端在握手期间关闭连接")
            hs.readMessage(msg2)
            val verifyCode = deriveVerificationCode(hs.handshakeHash())
            val noiseTransport = hs.intoTransport()

            socket = sock
            output = out
            transport = noiseTransport

            if (psk != null) {
                _state.value = HostClientState.AwaitingPairingConfirm(hostNameHint, verifyCode)
            }

            sendFrame(
                ClientFrame.Hello(
                    protocolMin = MIN_PROTOCOL_VERSION,
                    protocolMax = PROTOCOL_VERSION,
                    client = ClientInfo(name = "ArcPi Android", version = "0.1.0", platform = "android"),
                    deviceName = deviceName,
                    features = SUPPORTED_FEATURES,
                ),
            )
            val welcome = when (val first = readServerFrame(input, noiseTransport)) {
                is ServerFrame.Welcome -> first
                is ServerFrame.Closing -> throw HostRpcException("CLOSED", first.reason)
                null -> throw HostRpcException("CLOSED", "连接在确认前关闭")
                else -> throw HostRpcException("PROTOCOL", "期望 welcome 帧")
            }

            sock.soTimeout = CONNECTION_IDLE_TIMEOUT_MS.toInt()
            _state.value = HostClientState.Connected(welcome.host.name, welcome.host.version, chosenAddr)
            sendFrame(ClientFrame.Subscribe(sinceSeq = sinceSeq?.takeIf { it > 0 }))
            startLoops(input, noiseTransport)
            welcome
        } catch (err: Exception) {
            close()
            _state.value = HostClientState.Error(err.message ?: "连接失败")
            throw err
        }
    }

    private fun startLoops(input: InputStream, noiseTransport: NoiseTransport) {
        readJob = scope.launch {
            try {
                while (isActive) {
                    val frame = readServerFrame(input, noiseTransport) ?: break
                    when (frame) {
                        is ServerFrame.Response -> pending.remove(frame.id)?.complete(frame)
                        is ServerFrame.Event -> {
                            if (frame.seq > lastEventSeq) {
                                lastEventSeq = frame.seq
                            }
                            _events.emit(frame)
                        }
                        is ServerFrame.Pong -> Unit
                        is ServerFrame.Closing -> {
                            _state.value = HostClientState.Error("连接关闭：${frame.reason}")
                            break
                        }
                        is ServerFrame.Welcome -> Unit
                    }
                }
            } catch (err: Exception) {
                if (isActive && socket != null) {
                    _state.value = HostClientState.Error(err.message ?: "连接断开")
                }
            } finally {
                failPending("连接已断开")
                if (_state.value is HostClientState.Connected) {
                    _state.value = HostClientState.Disconnected
                }
            }
        }
        pingJob = scope.launch {
            while (isActive) {
                delay(KEEPALIVE_INTERVAL_MS)
                try {
                    sendFrame(ClientFrame.Ping(nextPingSeq.getAndIncrement()))
                } catch (_: Exception) {
                    close()
                    break
                }
            }
        }
    }

    private fun readServerFrame(input: InputStream, noiseTransport: NoiseTransport): ServerFrame? {
        val ciphertext = FrameCodec.readFrame(input) ?: return null
        val plaintext = noiseTransport.decrypt(ciphertext)
        return ArcPiJson.decodeFromString(ServerFrame.serializer(), plaintext.toString(Charsets.UTF_8))
    }

    private fun sendFrame(frame: ClientFrame) {
        val out = output ?: throw HostRpcException("NOT_CONNECTED", "尚未连接到电脑")
        val noiseTransport = transport ?: throw HostRpcException("NOT_CONNECTED", "加密通道未就绪")
        val json = ArcPiJson.encodeToString(ClientFrame.serializer(), frame).toByteArray(Charsets.UTF_8)
        synchronized(writeLock) {
            val ciphertext = noiseTransport.encrypt(json)
            FrameCodec.writeFrame(out, ciphertext)
        }
    }

    suspend fun request(
        method: String,
        params: JsonElement = JsonNull,
        timeoutMs: Long = 20_000,
    ): JsonElement = withContext(Dispatchers.IO) {
        val id = nextRequestId.getAndIncrement()
        val deferred = CompletableDeferred<ServerFrame.Response>()
        pending[id] = deferred
        try {
            sendFrame(ClientFrame.Request(id = id, method = method, params = params))
            val response = withTimeout(timeoutMs) { deferred.await() }
            if (!response.ok) {
                val err = response.error
                throw HostRpcException(err?.code ?: "RPC_ERROR", err?.message ?: "请求失败")
            }
            response.result ?: JsonNull
        } catch (err: Exception) {
            pending.remove(id)
            throw err
        }
    }

    suspend fun listSpaces(limit: Int = 100): List<SpaceSummary> {
        val res = request("spaces.list", buildJsonObject { put("limit", limit) })
        return ArcPiJson.decodeFromJsonElement(SpacesListResponse.serializer(), res).spaces
    }

    suspend fun listProfiles(limit: Int = 100): List<ProfileSummary> {
        val res = request("profiles.list", buildJsonObject { put("limit", limit) })
        return ArcPiJson.decodeFromJsonElement(ProfilesListResponse.serializer(), res).profiles
    }

    suspend fun listFiles(
        spaceId: String,
        path: String? = null,
        limit: Int = 200,
    ): FilesListResponse {
        val params = buildJsonObject {
            put("space_id", spaceId)
            if (!path.isNullOrBlank()) {
                put("path", path)
            }
            put("limit", limit)
        }
        val res = request("files.list", params)
        return ArcPiJson.decodeFromJsonElement(FilesListResponse.serializer(), res)
    }

    suspend fun readFile(
        spaceId: String,
        path: String,
        maxBytes: Int = 65_536,
    ): FileReadResponse {
        val res = request(
            "files.read",
            buildJsonObject {
                put("space_id", spaceId)
                put("path", path)
                put("max_bytes", maxBytes)
            },
        )
        return ArcPiJson.decodeFromJsonElement(FileReadResponse.serializer(), res)
    }

    suspend fun listSessions(limit: Int = 100, archived: Boolean = false): List<SessionSummary> {
        val res = request(
            "sessions.list",
            buildJsonObject {
                put("limit", limit)
                put("archived", archived)
            },
        )
        return ArcPiJson.decodeFromJsonElement(SessionsListResponse.serializer(), res).sessions
    }

    suspend fun getSessionSnapshot(sessionId: String): SessionSnapshot {
        val res = request("sessions.snapshot", buildJsonObject { put("session_id", sessionId) })
        return ArcPiJson.decodeFromJsonElement(SessionSnapshot.serializer(), res)
    }

    suspend fun createSession(
        cwd: String,
        kind: String,
        projectName: String,
        title: String,
        profileId: String? = null,
    ): SessionSummary {
        val res = request(
            "sessions.create",
            buildJsonObject {
                put("cwd", cwd)
                put("kind", kind)
                put("project_name", projectName)
                put("title", title)
                if (!profileId.isNullOrBlank()) {
                    put("profile_id", profileId)
                }
            },
        )
        return ArcPiJson.decodeFromJsonElement(SessionSummary.serializer(), res)
    }

    suspend fun sendMessage(sessionId: String, text: String) {
        request(
            "sessions.send",
            buildJsonObject {
                put("session_id", sessionId)
                put("text", text)
            },
        )
    }

    suspend fun interruptSession(sessionId: String) {
        request("sessions.interrupt", buildJsonObject { put("session_id", sessionId) })
    }

    suspend fun stopSession(sessionId: String) {
        request("sessions.stop", buildJsonObject { put("session_id", sessionId) })
    }

    suspend fun resolveApproval(sessionId: String, externalRequestId: String, decision: String) {
        request(
            "approvals.resolve",
            buildJsonObject {
                put("session_id", sessionId)
                put("external_request_id", externalRequestId)
                put("decision", decision)
            },
        )
    }

    private fun failPending(message: String) {
        val err = HostRpcException("DISCONNECTED", message)
        for ((id, def) in pending.entries) {
            if (pending.remove(id, def)) {
                def.completeExceptionally(err)
            }
        }
    }

    private fun dialFirstReachable(addresses: List<String>, timeoutMs: Int): Pair<Socket, String>? {
        val ordered = prioritizeAddresses(addresses)
        for ((index, trimmed) in ordered.withIndex()) {
            val sep = trimmed.lastIndexOf(':')
            if (sep <= 0 || sep == trimmed.lastIndex) continue
            val host = trimmed.substring(0, sep).trim('[', ']')
            val port = trimmed.substring(sep + 1).toIntOrNull() ?: continue
            val perAttemptTimeout = if (index + 1 < ordered.size) minOf(timeoutMs, 2_500) else timeoutMs
            val sock = Socket()
            try {
                sock.connect(InetSocketAddress(host, port), perAttemptTimeout)
                return sock to trimmed
            } catch (_: Exception) {
                try {
                    sock.close()
                } catch (_: Exception) {
                }
            }
        }
        return null
    }

    companion object {
        /** 按 局域网 → Tailscale → 其他直连 → 本机回环 优先级排序并去重候选地址。 */
        fun prioritizeAddresses(addresses: List<String>): List<String> {
            return addresses
                .map { it.trim() }
                .filter { it.isNotEmpty() }
                .distinct()
                .sortedBy { addressPriority(it) }
        }

        /** 返回候选地址对应的可读链路标签。 */
        fun classifyAddressTransport(address: String): String = when (addressPriority(address)) {
            0 -> "局域网"
            1 -> "Tailscale"
            3 -> "本机"
            else -> "直连"
        }

        private fun addressPriority(address: String): Int {
            val trimmed = address.trim()
            val sep = trimmed.lastIndexOf(':')
            val host = (if (sep > 0) trimmed.substring(0, sep) else trimmed).trim('[', ']')
            if (host.equals("localhost", ignoreCase = true) || host == "::1") return 3
            val parts = host.split('.')
            if (parts.size == 4) {
                val a = parts[0].toIntOrNull() ?: return 2
                val b = parts[1].toIntOrNull() ?: return 2
                return when {
                    a == 192 && b == 168 -> 0
                    a == 10 -> 0
                    a == 172 && b in 16..31 -> 0
                    a == 100 && b in 64..127 -> 1
                    a == 127 -> 3
                    else -> 2
                }
            }
            return 2
        }
    }

    override fun close() {
        readJob?.cancel()
        readJob = null
        pingJob?.cancel()
        pingJob = null
        val old = socket
        socket = null
        output = null
        transport = null
        try {
            old?.close()
        } catch (_: Exception) {
        }
        failPending("连接已关闭")
        if (_state.value !is HostClientState.Error) {
            _state.value = HostClientState.Disconnected
        }
    }
}
