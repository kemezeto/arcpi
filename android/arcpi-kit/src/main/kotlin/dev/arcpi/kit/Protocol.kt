package dev.arcpi.kit

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull

/** 当前协议版本（与 Rust `arcpi_remote::protocol::PROTOCOL_VERSION` 对齐）。 */
const val PROTOCOL_VERSION: Int = 1

/** 可协商的最低协议版本。 */
const val MIN_PROTOCOL_VERSION: Int = 1

/** Noise 通道格式绑定串（ASCII）。 */
const val CHANNEL_PROLOGUE: String = "arcpi-channel/1"

/** Noise 单条消息上限。 */
const val MAX_NOISE_MESSAGE: Int = 65_535

/** 建议客户端发送保活 Ping 的间隔（毫秒）。 */
const val KEEPALIVE_INTERVAL_MS: Long = 20_000

/** 服务端空闲连接超时（毫秒）。 */
const val CONNECTION_IDLE_TIMEOUT_MS: Long = 90_000

/** 当前宿主/客户端声明的可选能力（与 Rust `SUPPORTED_FEATURES` 对齐）。 */
val SUPPORTED_FEATURES: List<String> = listOf("since_seq", "files_ro", "profiles_list")

/** 通道内 JSON 编解码配置：`type` 判别字段、忽略未知字段、省略空值。 */
val ArcPiJson: Json = Json {
    classDiscriminator = "type"
    ignoreUnknownKeys = true
    encodeDefaults = true
    explicitNulls = false
}

@Serializable
data class ClientInfo(
    val name: String,
    val version: String,
    val platform: String = "",
)

@Serializable
data class HostInfo(val name: String, val version: String)

@Serializable
data class PairingWelcome(
    @SerialName("verification_code") val verificationCode: String,
)

@Serializable
data class RpcError(val code: String, val message: String)

/** 客户端 → 宿主通道帧。 */
@Serializable
sealed class ClientFrame {
    @Serializable
    @SerialName("hello")
    data class Hello(
        @SerialName("protocol_min") val protocolMin: Int,
        @SerialName("protocol_max") val protocolMax: Int,
        val client: ClientInfo,
        @SerialName("device_name") val deviceName: String = "",
        val features: List<String> = emptyList(),
    ) : ClientFrame()

    @Serializable
    @SerialName("request")
    data class Request(
        val id: Long,
        val method: String,
        val params: JsonElement = JsonNull,
    ) : ClientFrame()

    @Serializable
    @SerialName("subscribe")
    data class Subscribe(
        @SerialName("since_seq") val sinceSeq: Long? = null,
        @SerialName("session_ids") val sessionIds: List<String>? = null,
    ) : ClientFrame()

    @Serializable
    @SerialName("ping")
    data class Ping(val seq: Long) : ClientFrame()
}

/** 宿主 → 客户端通道帧。 */
@Serializable
sealed class ServerFrame {
    @Serializable
    @SerialName("welcome")
    data class Welcome(
        @SerialName("protocol_version") val protocolVersion: Int,
        val host: HostInfo,
        val features: List<String> = emptyList(),
        @SerialName("direct_addresses") val directAddresses: List<String> = emptyList(),
        val pairing: PairingWelcome? = null,
    ) : ServerFrame()

    @Serializable
    @SerialName("response")
    data class Response(
        val id: Long,
        val ok: Boolean,
        val result: JsonElement? = null,
        val error: RpcError? = null,
    ) : ServerFrame()

    @Serializable
    @SerialName("event")
    data class Event(val seq: Long, val envelope: JsonElement) : ServerFrame()

    @Serializable
    @SerialName("pong")
    data class Pong(val seq: Long) : ServerFrame()

    @Serializable
    @SerialName("closing")
    data class Closing(val reason: String) : ServerFrame()
}
