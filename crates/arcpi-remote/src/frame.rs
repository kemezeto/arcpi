//! 直连 TCP 分帧：2 字节大端长度前缀 + 载荷。
//!
//! 载荷是一条完整的 Noise 握手或传输消息（密文），上限为 [`MAX_FRAME_LEN`]。

use std::io::{Read, Write};

use arcpi_contract::AppResult;

use crate::protocol_error;

/// 长度前缀字节数。
pub const LENGTH_PREFIX_BYTES: usize = 2;

/// 单帧载荷上限（与 Noise 消息上限一致）。
pub const MAX_FRAME_LEN: usize = u16::MAX as usize;

/// 把载荷编码为带 2 字节大端长度前缀的帧。
pub fn encode_frame(payload: &[u8]) -> AppResult<Vec<u8>> {
    if payload.is_empty() {
        return Err(protocol_error("拒绝编码空帧"));
    }
    if payload.len() > MAX_FRAME_LEN {
        return Err(protocol_error(format!(
            "帧过大：{} 字节（上限 {MAX_FRAME_LEN}）",
            payload.len()
        )));
    }
    let mut out = Vec::with_capacity(LENGTH_PREFIX_BYTES + payload.len());
    out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// 写入一帧并刷新底层写入器。
pub fn write_frame<W: Write>(writer: &mut W, payload: &[u8]) -> AppResult<()> {
    let encoded = encode_frame(payload)?;
    writer
        .write_all(&encoded)
        .map_err(|err| protocol_error(format!("写入帧失败：{err}")))?;
    writer
        .flush()
        .map_err(|err| protocol_error(format!("刷新帧失败：{err}")))?;
    Ok(())
}

/// 读取一帧；连接在帧边界正常关闭时返回 `Ok(None)`。
pub fn read_frame<R: Read>(reader: &mut R) -> AppResult<Option<Vec<u8>>> {
    let mut header = [0u8; LENGTH_PREFIX_BYTES];
    match reader.read(&mut header[..1]) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(err) => return Err(protocol_error(format!("读取帧头失败：{err}"))),
    }
    reader
        .read_exact(&mut header[1..])
        .map_err(|err| protocol_error(format!("读取帧头失败：{err}")))?;

    let len = u16::from_be_bytes(header) as usize;
    if len == 0 {
        return Err(protocol_error("收到空帧"));
    }
    let mut payload = vec![0u8; len];
    reader
        .read_exact(&mut payload)
        .map_err(|err| protocol_error(format!("读取帧体失败：{err}")))?;
    Ok(Some(payload))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn ac_frame_roundtrip_preserves_bytes() {
        let payload = b"arcpi-frame-test";
        let encoded = encode_frame(payload).expect("encode frame");
        assert_eq!(&encoded[..2], &(payload.len() as u16).to_be_bytes());
        let mut cursor = Cursor::new(encoded);
        let decoded = read_frame(&mut cursor)
            .expect("read frame")
            .expect("frame present");
        assert_eq!(decoded, payload);
        assert!(read_frame(&mut cursor).expect("eof").is_none());
    }

    #[test]
    fn ac_frame_rejects_empty_and_oversize_payloads() {
        assert!(encode_frame(&[]).is_err());
        let oversized = vec![0u8; MAX_FRAME_LEN + 1];
        assert!(encode_frame(&oversized).is_err());
        let max = vec![7u8; MAX_FRAME_LEN];
        let encoded = encode_frame(&max).expect("max frame");
        assert_eq!(encoded.len(), LENGTH_PREFIX_BYTES + MAX_FRAME_LEN);
    }

    #[test]
    fn ac_frame_rejects_zero_length_and_truncated_frames() {
        let mut zero = Cursor::new(vec![0u8, 0u8]);
        assert!(read_frame(&mut zero).is_err());

        let mut partial_header = Cursor::new(vec![0u8]);
        assert!(read_frame(&mut partial_header).is_err());

        let mut truncated_body = Cursor::new(vec![0u8, 5u8, 1u8, 2u8]);
        assert!(read_frame(&mut truncated_body).is_err());
    }
}
