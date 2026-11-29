//! How a message's content is stored: its kind as JSON, compressed with zstd
//! when it is large, so a 2 MB tool output costs a fraction of that on disk.
//! One encoder or decoder serves a whole batch of messages, reusing its zstd
//! context; each compressed frame records its size, so it decodes in one pass.

use std::io;

use zstd::bulk::{Compressor, Decompressor};

use crate::model::MessageKind;

/// Content at least this long, in bytes of JSON, is stored compressed.
pub const COMPRESS_FROM: usize = 4 * 1024;

const LEVEL: i32 = 3;

/// Turns message content into its stored form.
pub struct Encoder(Compressor<'static>);

impl Encoder {
    pub fn new() -> io::Result<Self> {
        Ok(Self(Compressor::new(LEVEL)?))
    }

    /// The stored form of `kind`, and whether it is compressed.
    pub fn encode(&mut self, kind: &MessageKind) -> io::Result<(Vec<u8>, bool)> {
        let json = serde_json::to_vec(kind)?;
        if json.len() < COMPRESS_FROM {
            return Ok((json, false));
        }
        Ok((self.0.compress(&json)?, true))
    }
}

/// Reads stored message content back.
pub struct Decoder(Decompressor<'static>);

impl Decoder {
    pub fn new() -> io::Result<Self> {
        Ok(Self(Decompressor::new()?))
    }

    /// The kind stored as `bytes`.
    pub fn decode(&mut self, bytes: &[u8], compressed: bool) -> io::Result<MessageKind> {
        if !compressed {
            return Ok(serde_json::from_slice(bytes)?);
        }
        let size = Decompressor::upper_bound(bytes).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "compressed content does not record its size",
            )
        })?;
        Ok(serde_json::from_slice(&self.0.decompress(bytes, size)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Author;

    fn text(body: &str) -> MessageKind {
        crate::test_support::text(Author::Agent, body).kind
    }

    #[test]
    fn small_content_is_stored_as_plain_json() {
        let kind = text("fix the login loop");
        let (bytes, compressed) = Encoder::new().unwrap().encode(&kind).unwrap();
        assert!(!compressed);
        assert_eq!(bytes, serde_json::to_vec(&kind).unwrap());
        assert_eq!(
            Decoder::new().unwrap().decode(&bytes, compressed).unwrap(),
            kind
        );
    }

    #[test]
    fn large_content_is_compressed_and_read_back_intact() {
        let mut encoder = Encoder::new().unwrap();
        let mut decoder = Decoder::new().unwrap();
        for line in ["line of build output\n", "another kind of line\n"] {
            let kind = text(&line.repeat(1_000));
            let (bytes, compressed) = encoder.encode(&kind).unwrap();
            assert!(compressed);
            assert!(bytes.len() < serde_json::to_vec(&kind).unwrap().len() / 10);
            assert_eq!(decoder.decode(&bytes, compressed).unwrap(), kind);
        }
    }
}
