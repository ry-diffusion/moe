//! Compressed text columns (ADR 0045). A compressed value is stored as a SQLite BLOB holding one
//! zstd frame; a legacy value is SQLite TEXT. The storage class is the marker, so a read never has
//! to guess: TEXT is taken as is, a BLOB must start with the zstd magic or the read fails.

use rusqlite::types::{Type, ValueRef};

/// Compression level of every compressed value (measured: 64.9 MB of slices become 16.9 MB).
pub const LEVEL: i32 = 3;

const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// `text` as one zstd frame.
pub fn compress(text: &str) -> std::io::Result<Vec<u8>> {
    zstd::stream::encode_all(text.as_bytes(), LEVEL)
}

/// The text of one zstd frame; refuses bytes without the zstd magic.
pub fn decompress(bytes: &[u8]) -> std::io::Result<String> {
    if !bytes.starts_with(&MAGIC) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "stored blob is not a zstd frame"));
    }
    let raw = zstd::stream::decode_all(bytes)?;
    String::from_utf8(raw).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Column `i` as text, whichever format it is stored in (legacy TEXT or compressed BLOB).
pub fn column_text(r: &rusqlite::Row<'_>, i: usize) -> rusqlite::Result<String> {
    let fail = |t: Type, e: Box<dyn std::error::Error + Send + Sync>| rusqlite::Error::FromSqlConversionFailure(i, t, e);
    match r.get_ref(i)? {
        ValueRef::Text(t) => String::from_utf8(t.to_vec()).map_err(|e| fail(Type::Text, Box::new(e))),
        ValueRef::Blob(b) => decompress(b).map_err(|e| fail(Type::Blob, Box::new(e))),
        other => Err(rusqlite::Error::InvalidColumnType(i, "text or zstd blob".into(), other.data_type())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_shrinks_repetitive_json() {
        let text = r#"[{"role":"user","text":"hello hello hello"}]"#.repeat(200);
        let z = compress(&text).unwrap();
        assert!(z.len() < text.len() / 5);
        assert_eq!(decompress(&z).unwrap(), text);
        assert_eq!(decompress(&compress("").unwrap()).unwrap(), "");
    }

    #[test]
    fn a_blob_without_the_magic_is_an_error_not_a_guess() {
        assert!(decompress(b"[1,2,3]").is_err());
    }
}
