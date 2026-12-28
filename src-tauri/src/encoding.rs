//! Text encodings of the files the editor opens: UTF-8, UTF-16 with its mark, and
//! Windows-1252, the "ANSI" of Western Windows. A file is saved as it was read.

pub const UTF8: &str = "utf-8";
pub const UTF16LE: &str = "utf-16le";
pub const UTF16BE: &str = "utf-16be";
pub const ANSI: &str = "windows-1252";

/// Error of `encode` for a text that Windows-1252 cannot hold.
pub const UNENCODABLE: &str = "UNENCODABLE";

/// The characters of the bytes 0x80..0xA0. The five unused ones keep their code.
const HIGH: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

/// The text of a file and its encoding. A UTF-8 mark stays in the text.
pub fn decode(bytes: &[u8]) -> Result<(String, &'static str), String> {
    let utf16 = match bytes {
        [0xFF, 0xFE, rest @ ..] => Some((rest, UTF16LE)),
        [0xFE, 0xFF, rest @ ..] => Some((rest, UTF16BE)),
        _ => None,
    };
    if let Some((rest, encoding)) = utf16 {
        let invalid = || "File UTF-16 non valido: non si può aprire.".to_string();
        if rest.len() % 2 != 0 {
            return Err(invalid());
        }
        let (pairs, _) = rest.as_chunks::<2>();
        let units = pairs.iter().map(|&pair| {
            if encoding == UTF16LE {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        });
        let text: String = char::decode_utf16(units)
            .collect::<Result<_, _>>()
            .map_err(|_| invalid())?;
        if text.contains('\0') {
            return Err("File binario: non si può aprire.".into());
        }
        return Ok((text, encoding));
    }
    if bytes.contains(&0) {
        return Err("File binario: non si può aprire.".into());
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_string(), UTF8));
    }
    // Any byte is a Windows-1252 character: control bytes tell a binary file apart.
    if bytes.iter().any(|&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C | 0x1B)) {
        return Err("File binario: non si può aprire.".into());
    }
    let text = bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect();
    Ok((text, ANSI))
}

/// The bytes to write. An unknown encoding is an error, never a silent UTF-8.
pub fn encode(text: &str, encoding: &str) -> Result<Vec<u8>, String> {
    match encoding {
        UTF8 => Ok(text.as_bytes().to_vec()),
        UTF16LE => Ok([0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect()),
        UTF16BE => Ok([0xFE, 0xFF]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
            .collect()),
        ANSI => text
            .chars()
            .map(|c| match u32::from(c) {
                code @ (0..0x80 | 0xA0..=0xFF) => Ok(code as u8),
                _ => HIGH
                    .iter()
                    .position(|&h| h == c)
                    .map(|i| 0x80 + i as u8)
                    .ok_or_else(|| UNENCODABLE.to_string()),
            })
            .collect(),
        other => Err(format!("Codifica sconosciuta: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_saved_as_it_was_read() {
        let cases: [(&[u8], &str, &str); 4] = [
            (b"\xEF\xBB\xBFperch\xC3\xA9\r\n", "\u{feff}perché\r\n", UTF8),
            (b"perch\xE9 \x80 \x93ok\x94\r\n", "perché € “ok”\r\n", ANSI),
            (b"\xFF\xFEa\0\xE9\0", "aé", UTF16LE),
            (b"\xFE\xFF\0a\0\xE9", "aé", UTF16BE),
        ];
        for (bytes, text, encoding) in cases {
            assert_eq!(decode(bytes).unwrap(), (text.to_string(), encoding));
            assert_eq!(encode(text, encoding).unwrap(), bytes, "{encoding}");
        }
        let every: Vec<u8> = (0x80..=0xFF).collect();
        let (text, _) = decode(&every).unwrap();
        assert_eq!(encode(&text, ANSI).unwrap(), every);
    }

    #[test]
    fn refuses_binaries_broken_utf16_and_characters_out_of_range() {
        assert!(decode(b"a\0b").is_err());
        assert!(decode(b"\x01\x02\xE9").is_err());
        assert!(decode(b"\xFF\xFEa").is_err());
        assert!(decode(b"\xFF\xFE\x00\xD8").is_err());
        assert_eq!(encode("ok 😀", ANSI).unwrap_err(), UNENCODABLE);
        assert!(encode("a", "latin-9").is_err());
    }
}
