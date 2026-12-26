package dev.arcpi.kit

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.decodeFromString
import kotlinx.serialization.encodeToString
import java.util.Base64
import java.util.Locale

/** 8 位短码字符集：排除 `0`、`O`、`1`、`I`、`L` 等易混字符。 */
const val SHORT_CODE_ALPHABET: String = "23456789ABCDEFGHJKMNPQRSTUVWXYZ"

/** 短码字符数（不含连字符）。 */
const val SHORT_CODE_LENGTH: Int = 8

/** 短码有效期（毫秒）。 */
const val SHORT_CODE_TTL_MS: Long = 5 * 60_000

/** 短码最多失败次数。 */
const val SHORT_CODE_MAX_ATTEMPTS: Int = 5

/** 配对密钥字节数。 */
const val PAIRING_SECRET_LEN: Int = 32

/** 配对链接前缀；秘密放在 `#` 片段中。 */
const val PAIRING_LINK_PREFIX: String = "arcpi://pair#"

/** 配对载荷版本。 */
const val PAIRING_PAYLOAD_VERSION: Int = 1

class PairingException(message: String) : Exception(message)

private val URL_ENCODER: Base64.Encoder = Base64.getUrlEncoder().withoutPadding()
private val URL_DECODER: Base64.Decoder = Base64.getUrlDecoder()

/** 配对载荷：二维码/链接中携带的内容（字段与 Rust `PairingPayload` 对齐）。 */
@Serializable
data class PairingPayload(
    val version: Int,
    @SerialName("host_public_key") val hostPublicKey: String,
    @SerialName("host_name") val hostName: String,
    val addresses: List<String>,
    val secret: String,
    @SerialName("expires_at_ms") val expiresAtMs: Long,
    val relay: String? = null,
) {
    fun hostPublicKeyBytes(): ByteArray = decodeFixed32(hostPublicKey, "主机公钥")

    fun secretBytes(): ByteArray = decodeFixed32(secret, "配对密钥")

    fun isExpired(nowMs: Long): Boolean = nowMs >= expiresAtMs

    fun validate() {
        if (version != PAIRING_PAYLOAD_VERSION) {
            throw PairingException("不支持的配对载荷版本：$version")
        }
        if (hostName.trim().isEmpty() || hostName.length > 64) {
            throw PairingException("主机名长度必须为 1~64 字符")
        }
        if (addresses.isEmpty()) {
            throw PairingException("配对载荷至少需要一个直连地址")
        }
        if (addresses.size > 8) {
            throw PairingException("配对载荷直连地址过多")
        }
        for (address in addresses) {
            val trimmed = address.trim()
            if (trimmed.isEmpty() || trimmed.length > 256) {
                throw PairingException("配对载荷包含非法直连地址")
            }
        }
        if (expiresAtMs <= 0) {
            throw PairingException("配对载荷过期时间非法")
        }
        hostPublicKeyBytes()
        secretBytes()
    }

    /** 编码为 `arcpi://pair#<base64url(JSON)>` 链接。 */
    fun toLink(): String {
        validate()
        val json = ArcPiJson.encodeToString(PairingPayload.serializer(), this).toByteArray(Charsets.UTF_8)
        return PAIRING_LINK_PREFIX + URL_ENCODER.encodeToString(json)
    }

    companion object {
        fun new(
            hostPublicKey: ByteArray,
            hostName: String,
            addresses: List<String>,
            secret: ByteArray,
            expiresAtMs: Long,
            relay: String? = null,
        ): PairingPayload {
            if (hostPublicKey.size != 32) {
                throw PairingException("主机公钥长度必须为 32 字节")
            }
            if (secret.size != 32) {
                throw PairingException("配对密钥长度必须为 32 字节")
            }
            val payload = PairingPayload(
                version = PAIRING_PAYLOAD_VERSION,
                hostPublicKey = URL_ENCODER.encodeToString(hostPublicKey),
                hostName = hostName,
                addresses = addresses,
                secret = URL_ENCODER.encodeToString(secret),
                expiresAtMs = expiresAtMs,
                relay = relay,
            )
            payload.validate()
            return payload
        }

        fun fromLink(link: String): PairingPayload {
            val trimmed = link.trim()
            if (!trimmed.startsWith(PAIRING_LINK_PREFIX)) {
                throw PairingException("配对链接前缀非法")
            }
            val encoded = trimmed.removePrefix(PAIRING_LINK_PREFIX)
            val bytes = try {
                URL_DECODER.decode(encoded)
            } catch (err: IllegalArgumentException) {
                throw PairingException("配对链接编码非法：${err.message}")
            }
            val payload = try {
                ArcPiJson.decodeFromString(PairingPayload.serializer(), bytes.toString(Charsets.UTF_8))
            } catch (err: Exception) {
                throw PairingException("配对载荷解析失败：${err.message}")
            }
            payload.validate()
            return payload
        }

        /** 兼容 `arcpi://pair#<b64>` 与网页链接 `http://<host>:<port>/#pair=<b64>`。 */
        fun fromAnyLink(raw: String): PairingPayload {
            val trimmed = raw.trim()
            val idxHashPair = trimmed.indexOf("#pair=")
            val b64 = when {
                trimmed.startsWith(PAIRING_LINK_PREFIX) -> trimmed.removePrefix(PAIRING_LINK_PREFIX)
                idxHashPair >= 0 -> trimmed.substring(idxHashPair + 6)
                trimmed.contains('#') -> trimmed.substring(trimmed.indexOf('#') + 1)
                else -> trimmed
            }.trim()
            return fromLink(PAIRING_LINK_PREFIX + b64)
        }
    }
}

private fun decodeFixed32(encoded: String, field: String): ByteArray {
    val bytes = try {
        URL_DECODER.decode(encoded.trim())
    } catch (err: IllegalArgumentException) {
        throw PairingException("$field 不是合法 Base64URL：${err.message}")
    }
    if (bytes.size != 32) {
        throw PairingException("$field 长度必须为 32 字节")
    }
    return bytes
}

/** 由 Noise 握手哈希派生 6 位校验码（前 4 字节大端 mod 1,000,000，左补零）。 */
fun deriveVerificationCode(handshakeHash: ByteArray): String {
    if (handshakeHash.size < 4) {
        throw PairingException("握手哈希长度不足")
    }
    val value = (
        ((handshakeHash[0].toLong() and 0xFF) shl 24) or
            ((handshakeHash[1].toLong() and 0xFF) shl 16) or
            ((handshakeHash[2].toLong() and 0xFF) shl 8) or
            (handshakeHash[3].toLong() and 0xFF)
        ) % 1_000_000L
    return String.format(Locale.ROOT, "%06d", value)
}

/** 规范化用户输入的短码（忽略大小写、空白与连字符），非法时返回 `null`。 */
fun normalizeShortCode(raw: String): String? {
    val cleaned = StringBuilder(SHORT_CODE_LENGTH)
    for (ch in raw) {
        if (ch.isWhitespace() || ch == '-' || ch in '\u2010'..'\u2015') {
            continue
        }
        if (ch.code > 0x7F) {
            return null
        }
        val upper = ch.uppercaseChar()
        if (upper !in SHORT_CODE_ALPHABET) {
            return null
        }
        cleaned.append(upper)
    }
    if (cleaned.length != SHORT_CODE_LENGTH) {
        return null
    }
    return "${cleaned.substring(0, 4)}-${cleaned.substring(4)}"
}
