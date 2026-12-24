package dev.arcpi.kit

import java.io.InputStream
import java.io.OutputStream

class FrameException(message: String) : Exception(message)

/** 直连 TCP 分帧：2 字节大端长度前缀 + 载荷（与 Rust `arcpi_remote::frame` 对齐）。 */
object FrameCodec {
    const val LENGTH_PREFIX_BYTES: Int = 2
    const val MAX_FRAME_LEN: Int = 65_535

    fun encodeFrame(payload: ByteArray): ByteArray {
        if (payload.isEmpty()) {
            throw FrameException("拒绝编码空帧")
        }
        if (payload.size > MAX_FRAME_LEN) {
            throw FrameException("帧过大：${payload.size} 字节（上限 $MAX_FRAME_LEN）")
        }
        val out = ByteArray(LENGTH_PREFIX_BYTES + payload.size)
        out[0] = ((payload.size ushr 8) and 0xFF).toByte()
        out[1] = (payload.size and 0xFF).toByte()
        System.arraycopy(payload, 0, out, LENGTH_PREFIX_BYTES, payload.size)
        return out
    }

    fun writeFrame(output: OutputStream, payload: ByteArray) {
        output.write(encodeFrame(payload))
        output.flush()
    }

    /** 读取一帧；流在帧边界正常结束返回 `null`。 */
    fun readFrame(input: InputStream): ByteArray? {
        val first = input.read()
        if (first == -1) {
            return null
        }
        val second = input.read()
        if (second == -1) {
            throw FrameException("读取帧头失败：帧头截断")
        }
        val length = (first shl 8) or second
        if (length == 0) {
            throw FrameException("收到空帧")
        }
        val payload = ByteArray(length)
        var offset = 0
        while (offset < length) {
            val read = input.read(payload, offset, length - offset)
            if (read == -1) {
                throw FrameException("读取帧体失败：帧体截断")
            }
            offset += read
        }
        return payload
    }
}
