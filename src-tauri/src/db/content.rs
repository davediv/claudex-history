//! How a message's content is stored: its kind as JSON, compressed with zstd
//! when it is large, so a 2 MB tool output costs a fraction of that on disk.

use std::io;

use crate::model::MessageKind;

/// Content at least this long, in bytes of JSON, is stored compressed.
pub const COMPRESS_FROM: usize = 4 * 1024;

const LEVEL: i32 = 3;

/// The stored form of `kind`, and whether it is compressed.
pub fn encode(kind: &MessageKind) -> io::Result<(Vec<u8>, bool)> {
    let json = serde_json::to_vec(kind)?;
    if json.len() < COMPRESS_FROM {
        return Ok((json, false));
    }
    Ok((zstd::encode_all(json.as_slice(), LEVEL)?, true))
}

/// The kind stored as `bytes`.
pub fn decode(bytes: &[u8], compressed: bool) -> io::Result<MessageKind> {
    let kind = if compressed {
        serde_json::from_slice(&zstd::decode_all(bytes)?)?
    } else {
        serde_json::from_slice(bytes)?
    };
    Ok(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> MessageKind {
        MessageKind::Text {
            text: text.into(),
            images: Vec::new(),
        }
    }

    #[test]
    fn small_content_is_stored_as_plain_json() {
        let kind = text("fix the login loop");
        let (bytes, compressed) = encode(&kind).unwrap();
        assert!(!compressed);
        assert_eq!(bytes, serde_json::to_vec(&kind).unwrap());
        assert_eq!(decode(&bytes, compressed).unwrap(), kind);
    }

    #[test]
    fn large_content_is_compressed_and_read_back_intact() {
        let kind = text(&"line of build output\n".repeat(1_000));
        let (bytes, compressed) = encode(&kind).unwrap();
        assert!(compressed);
        assert!(bytes.len() < serde_json::to_vec(&kind).unwrap().len() / 10);
        assert_eq!(decode(&bytes, compressed).unwrap(), kind);
    }
}
