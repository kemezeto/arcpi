package dev.arcpi.kit

import org.bouncycastle.math.ec.rfc7748.X25519
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.security.GeneralSecurityException
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

const val PAIRED_PATTERN: String = "Noise_IK_25519_AESGCM_SHA256"
const val PAIRING_PATTERN: String = "Noise_IKpsk1_25519_AESGCM_SHA256"

class NoiseException(message: String) : Exception(message)

/** Noise 静态/临时密钥对（X25519）。 */
class NoiseKeyPair(val privateKey: ByteArray, val publicKey: ByteArray) {
    companion object {
        fun generate(random: SecureRandom = SecureRandom()): NoiseKeyPair {
            val privateKey = ByteArray(32)
            X25519.generatePrivateKey(random, privateKey)
            val publicKey = ByteArray(32)
            X25519.generatePublicKey(privateKey, 0, publicKey, 0)
            return NoiseKeyPair(privateKey, publicKey)
        }

        fun publicFromPrivate(privateKey: ByteArray): ByteArray {
            require(privateKey.size == 32) { "X25519 私钥必须为 32 字节" }
            val publicKey = ByteArray(32)
            X25519.generatePublicKey(privateKey, 0, publicKey, 0)
            return publicKey
        }
    }
}

private const val HASH_LEN = 32
private const val DH_LEN = 32
private const val TAG_LEN = 16

private enum class Token { E, S, ES, SE, SS, EE, PSK }

private fun tokensFor(pattern: String, messageIndex: Int): List<Token> {
    val psk = pattern.contains("psk")
    return when {
        pattern == PAIRED_PATTERN || pattern == PAIRING_PATTERN -> when (messageIndex) {
            0 -> buildList {
                add(Token.E)
                add(Token.ES)
                add(Token.S)
                add(Token.SS)
                if (psk) add(Token.PSK)
            }
            1 -> listOf(Token.E, Token.EE, Token.SE)
            else -> throw NoiseException("不支持的 Noise 握手消息序号：$messageIndex")
        }
        else -> throw NoiseException("不支持的 Noise 握手模式：$pattern")
    }
}

private fun sha256(vararg parts: ByteArray): ByteArray {
    val digest = MessageDigest.getInstance("SHA-256")
    for (part in parts) {
        digest.update(part)
    }
    return digest.digest()
}

private fun hmacSha256(key: ByteArray, data: ByteArray): ByteArray {
    val mac = Mac.getInstance("HmacSHA256")
    mac.init(SecretKeySpec(key, "HmacSHA256"))
    return mac.doFinal(data)
}

private fun hkdf(chainingKey: ByteArray, inputKeyMaterial: ByteArray, outputs: Int): List<ByteArray> {
    val tempKey = hmacSha256(chainingKey, inputKeyMaterial)
    val result = ArrayList<ByteArray>(outputs)
    var last = ByteArray(0)
    for (index in 1..outputs) {
        val data = ByteArray(last.size + 1)
        System.arraycopy(last, 0, data, 0, last.size)
        data[last.size] = index.toByte()
        last = hmacSha256(tempKey, data)
        result.add(last)
    }
    return result
}

private fun noiseNonce(nonce: Long): ByteArray {
    val bytes = ByteArray(12)
    for (index in 0 until 8) {
        bytes[4 + index] = ((nonce ushr (8 * index)) and 0xFF).toByte()
    }
    return bytes
}

internal class CipherState(
    key: ByteArray? = null,
    private var nonce: Long = 0L,
) {
    private var key: ByteArray? = key?.copyOf()

    fun hasKey(): Boolean = key != null

    fun initializeKey(newKey: ByteArray) {
        key = newKey.copyOf()
        nonce = 0
    }

    fun encryptWithAd(ad: ByteArray, plaintext: ByteArray): ByteArray {
        val currentKey = key ?: return plaintext.copyOf()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.ENCRYPT_MODE,
            SecretKeySpec(currentKey, "AES"),
            GCMParameterSpec(128, noiseNonce(nonce)),
        )
        cipher.updateAAD(ad)
        val output = cipher.doFinal(plaintext)
        nonce++
        return output
    }

    fun decryptWithAd(ad: ByteArray, ciphertext: ByteArray): ByteArray {
        val currentKey = key ?: return ciphertext.copyOf()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.DECRYPT_MODE,
            SecretKeySpec(currentKey, "AES"),
            GCMParameterSpec(128, noiseNonce(nonce)),
        )
        cipher.updateAAD(ad)
        val output = try {
            cipher.doFinal(ciphertext)
        } catch (_: GeneralSecurityException) {
            throw NoiseException("Noise 密文校验失败")
        }
        nonce++
        return output
    }
}

private class SymmetricState(protocolName: String, prologue: ByteArray) {
    var h: ByteArray = ByteArray(HASH_LEN)
        private set
    private var ck: ByteArray = ByteArray(HASH_LEN)
    private val cipher = CipherState()

    init {
        val nameBytes = protocolName.toByteArray(Charsets.US_ASCII)
        if (nameBytes.size <= HASH_LEN) {
            System.arraycopy(nameBytes, 0, h, 0, nameBytes.size)
        } else {
            h = sha256(nameBytes)
        }
        ck = h.copyOf()
        mixHash(prologue)
    }

    fun hasKey(): Boolean = cipher.hasKey()

    fun mixHash(data: ByteArray) {
        h = sha256(h, data)
    }

    fun mixKey(inputKeyMaterial: ByteArray) {
        val outputs = hkdf(ck, inputKeyMaterial, 2)
        ck = outputs[0]
        cipher.initializeKey(outputs[1])
    }

    fun mixKeyAndHash(inputKeyMaterial: ByteArray) {
        val outputs = hkdf(ck, inputKeyMaterial, 3)
        ck = outputs[0]
        mixHash(outputs[1])
        cipher.initializeKey(outputs[2])
    }

    fun encryptAndHash(plaintext: ByteArray): ByteArray {
        val ciphertext = cipher.encryptWithAd(h, plaintext)
        mixHash(ciphertext)
        return ciphertext
    }

    fun decryptAndHash(ciphertext: ByteArray): ByteArray {
        val plaintext = cipher.decryptWithAd(h, ciphertext)
        mixHash(ciphertext)
        return plaintext
    }

    fun split(): Pair<CipherState, CipherState> {
        val outputs = hkdf(ck, ByteArray(0), 2)
        return CipherState(outputs[0]) to CipherState(outputs[1])
    }
}

/** Noise 传输通道（握手完成后）。 */
class NoiseTransport internal constructor(
    private val sendCipher: CipherState,
    private val receiveCipher: CipherState,
) {
    fun encrypt(plaintext: ByteArray): ByteArray {
        if (plaintext.size + TAG_LEN > MAX_NOISE_MESSAGE) {
            throw NoiseException("加密载荷过大：${plaintext.size} 字节")
        }
        return sendCipher.encryptWithAd(ByteArray(0), plaintext)
    }

    fun decrypt(ciphertext: ByteArray): ByteArray {
        if (ciphertext.size < TAG_LEN || ciphertext.size > MAX_NOISE_MESSAGE) {
            throw NoiseException("Noise 密文长度非法")
        }
        return receiveCipher.decryptWithAd(ByteArray(0), ciphertext)
    }
}

/**
 * Noise_IK / Noise_IKpsk1（25519 + AESGCM + SHA256）握手状态机。
 *
 * `ephemeralPrivate` 仅用于确定性测试向量与测试；正常运行时留空使用安全随机数。
 */
class NoiseHandshake(
    private val pattern: String,
    private val initiator: Boolean,
    localStaticPrivate: ByteArray,
    remoteStaticPublic: ByteArray? = null,
    psk: ByteArray? = null,
    private val ephemeralPrivate: ByteArray? = null,
    prologue: ByteArray = CHANNEL_PROLOGUE.toByteArray(Charsets.US_ASCII),
) {
    private val isPsk = pattern.contains("psk")
    private val localStatic = localStaticPrivate.copyOf()
    private var localEphemeral: ByteArray? = null
    private var remoteStatic: ByteArray? = remoteStaticPublic?.copyOf()
    private var remoteEphemeral: ByteArray? = null
    private val pskKey: ByteArray? = psk?.copyOf()
    private val symmetric = SymmetricState(pattern, prologue)
    private var nextMessageIndex = 0
    private var finished = false

    init {
        if (pattern != PAIRED_PATTERN && pattern != PAIRING_PATTERN) {
            throw NoiseException("不支持的 Noise 握手模式：$pattern")
        }
        if (localStatic.size != DH_LEN) {
            throw NoiseException("本地静态私钥长度必须为 32 字节")
        }
        if (remoteStaticPublic != null && remoteStaticPublic.size != DH_LEN) {
            throw NoiseException("远端静态公钥长度必须为 32 字节")
        }
        if (ephemeralPrivate != null && ephemeralPrivate.size != DH_LEN) {
            throw NoiseException("临时私钥长度必须为 32 字节")
        }
        if (isPsk && (pskKey == null || pskKey.size != 32)) {
            throw NoiseException("IKpsk1 需要 32 字节 PSK")
        }
        if (initiator && remoteStatic == null) {
            throw NoiseException("发起方必须提供主机静态公钥")
        }
        // IK / IKpsk1 的预消息 `<- s`：双方均把应答方（主机）静态公钥混入握手哈希。
        val hostStaticPublic = if (initiator) requireRemoteStatic() else publicKeyOf(localStatic)
        symmetric.mixHash(hostStaticPublic)
    }

    val isFinished: Boolean
        get() = finished

    fun handshakeHash(): ByteArray = symmetric.h.copyOf()

    fun remoteStaticPublic(): ByteArray? = remoteStatic?.copyOf()

    fun writeMessage(payload: ByteArray): ByteArray {
        if (finished) {
            throw NoiseException("Noise 握手已结束")
        }
        val writingInitiator = nextMessageIndex % 2 == 0
        if (writingInitiator != initiator) {
            throw NoiseException("尚未轮到本端写入握手消息")
        }
        val out = ByteArrayOutputStream()
        for (token in tokensFor(pattern, nextMessageIndex)) {
            writeToken(token, out)
        }
        out.write(symmetric.encryptAndHash(payload))
        nextMessageIndex++
        if (nextMessageIndex >= 2) {
            finished = true
        }
        return out.toByteArray()
    }

    fun readMessage(message: ByteArray): ByteArray {
        if (finished) {
            throw NoiseException("Noise 握手已结束")
        }
        val readingInitiator = nextMessageIndex % 2 == 0
        if (readingInitiator == initiator) {
            throw NoiseException("尚未轮到本端读取握手消息")
        }
        val input = ByteArrayInputStream(message)
        for (token in tokensFor(pattern, nextMessageIndex)) {
            readToken(token, input)
        }
        val payload = symmetric.decryptAndHash(input.readBytes())
        nextMessageIndex++
        if (nextMessageIndex >= 2) {
            finished = true
        }
        return payload
    }

    fun intoTransport(): NoiseTransport {
        if (!finished) {
            throw NoiseException("Noise 握手尚未完成")
        }
        val (first, second) = symmetric.split()
        return if (initiator) {
            NoiseTransport(first, second)
        } else {
            NoiseTransport(second, first)
        }
    }

    private fun writeToken(token: Token, out: ByteArrayOutputStream) {
        when (token) {
            Token.E -> {
                val privateKey = ephemeralPrivate?.copyOf()
                    ?: ByteArray(DH_LEN).also { X25519.generatePrivateKey(SecureRandom(), it) }
                localEphemeral = privateKey
                val publicKey = publicKeyOf(privateKey)
                out.write(publicKey)
                symmetric.mixHash(publicKey)
                if (isPsk) {
                    symmetric.mixKey(publicKey)
                }
            }
            Token.S -> {
                out.write(symmetric.encryptAndHash(publicKeyOf(localStatic)))
            }
            Token.ES -> {
                val shared = if (initiator) {
                    dh(requireLocalEphemeral(), requireRemoteStatic())
                } else {
                    dh(localStatic, requireRemoteEphemeral())
                }
                symmetric.mixKey(shared)
            }
            Token.SE -> {
                val shared = if (initiator) {
                    dh(localStatic, requireRemoteEphemeral())
                } else {
                    dh(requireLocalEphemeral(), requireRemoteStatic())
                }
                symmetric.mixKey(shared)
            }
            Token.SS -> {
                symmetric.mixKey(dh(localStatic, requireRemoteStatic()))
            }
            Token.EE -> {
                symmetric.mixKey(dh(requireLocalEphemeral(), requireRemoteEphemeral()))
            }
            Token.PSK -> {
                val key = pskKey ?: throw NoiseException("缺少 PSK")
                symmetric.mixKeyAndHash(key)
            }
        }
    }

    private fun readToken(token: Token, input: ByteArrayInputStream) {
        when (token) {
            Token.E -> {
                val publicKey = readExact(input, DH_LEN)
                remoteEphemeral = publicKey
                symmetric.mixHash(publicKey)
                if (isPsk) {
                    symmetric.mixKey(publicKey)
                }
            }
            Token.S -> {
                val encryptedLen = DH_LEN + if (symmetric.hasKey()) TAG_LEN else 0
                val encrypted = readExact(input, encryptedLen)
                val decoded = symmetric.decryptAndHash(encrypted)
                if (decoded.size != DH_LEN) {
                    throw NoiseException("Noise 静态公钥长度异常")
                }
                remoteStatic = decoded
            }
            Token.ES -> {
                val shared = if (initiator) {
                    dh(requireLocalEphemeral(), requireRemoteStatic())
                } else {
                    dh(localStatic, requireRemoteEphemeral())
                }
                symmetric.mixKey(shared)
            }
            Token.SE -> {
                val shared = if (initiator) {
                    dh(localStatic, requireRemoteEphemeral())
                } else {
                    dh(requireLocalEphemeral(), requireRemoteStatic())
                }
                symmetric.mixKey(shared)
            }
            Token.SS -> {
                symmetric.mixKey(dh(localStatic, requireRemoteStatic()))
            }
            Token.EE -> {
                symmetric.mixKey(dh(requireLocalEphemeral(), requireRemoteEphemeral()))
            }
            Token.PSK -> {
                val key = pskKey ?: throw NoiseException("缺少 PSK")
                symmetric.mixKeyAndHash(key)
            }
        }
    }

    private fun requireLocalEphemeral(): ByteArray =
        localEphemeral ?: throw NoiseException("本地临时密钥尚未生成")

    private fun requireRemoteEphemeral(): ByteArray =
        remoteEphemeral ?: throw NoiseException("尚未收到对端临时公钥")

    private fun requireRemoteStatic(): ByteArray =
        remoteStatic ?: throw NoiseException("尚未获得对端静态公钥")

    private companion object {
        fun publicKeyOf(privateKey: ByteArray): ByteArray = NoiseKeyPair.publicFromPrivate(privateKey)

        fun dh(privateKey: ByteArray, publicKey: ByteArray): ByteArray {
            val shared = ByteArray(DH_LEN)
            val agreed = X25519.calculateAgreement(privateKey, 0, publicKey, 0, shared, 0)
            if (!agreed) {
                throw NoiseException("Noise DH 协商失败")
            }
            return shared
        }

        fun readExact(input: ByteArrayInputStream, length: Int): ByteArray {
            val out = ByteArray(length)
            var offset = 0
            while (offset < length) {
                val read = input.read(out, offset, length - offset)
                if (read == -1) {
                    throw NoiseException("Noise 握手消息截断")
                }
                offset += read
            }
            return out
        }
    }
}
