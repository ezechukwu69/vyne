//! Turning file contents into text and back without changing them.

use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::io::{self, Write};

use crate::text::Text;

const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

/// How a file separates its lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineEnding {
    /// Every line break is LF, or there is none.
    #[default]
    Lf,
    /// Every line break is CRLF. The buffer holds LF.
    CrLf,
    /// Every line break is CR, as `.editorconfig` asked. The buffer holds LF.
    Cr,
    /// Both occur. The buffer holds the file's bytes unchanged.
    Mixed,
}

/// How a file's characters are written as bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charset {
    #[default]
    Utf8,
    Latin1,
    Utf16Le,
    Utf16Be,
}

impl Charset {
    /// Its name as it is shown.
    pub fn name(self) -> &'static str {
        match self {
            Charset::Utf8 => "UTF-8",
            Charset::Latin1 => "Latin-1",
            Charset::Utf16Le => "UTF-16LE",
            Charset::Utf16Be => "UTF-16BE",
        }
    }
}

/// What must be remembered about a file to write it back as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileFormat {
    pub line_ending: LineEnding,
    pub byte_order_mark: bool,
    pub charset: Charset,
}

/// What a project asks of its files: what it leaves out is as the file has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AskedFormat {
    pub line_ending: Option<LineEnding>,
    pub charset: Option<Charset>,
    pub byte_order_mark: Option<bool>,
}

impl AskedFormat {
    /// The format of a file that is not there yet.
    pub fn new_file(self) -> FileFormat {
        let charset = self.charset.unwrap_or_default();
        // UTF-16 without a mark is hard for others to tell apart.
        let wide = matches!(charset, Charset::Utf16Le | Charset::Utf16Be);
        FileFormat {
            line_ending: self.line_ending.unwrap_or_default(),
            byte_order_mark: self.byte_order_mark.unwrap_or(wide),
            charset,
        }
    }
}

/// The file is not valid in its charset. Loading it anyway would damage it on save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// Offset in the file of the first invalid byte.
    pub offset: usize,
    /// What it was read as.
    pub charset: Charset,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.charset.name();
        write!(f, "not valid {name} at byte {}", self.offset)
    }
}

impl Error for DecodeError {}

/// Reads the contents of a file.
pub fn decode(bytes: &[u8]) -> Result<(Text, FileFormat), DecodeError> {
    decode_as(bytes, AskedFormat::default())
}

/// Reads the contents of a file that is to be written as `asked`. A byte order mark
/// and bytes that cannot be what was asked count for more than the asking, and the
/// file is converted when it is next saved.
pub fn decode_as(bytes: &[u8], asked: AskedFormat) -> Result<(Text, FileFormat), DecodeError> {
    let (written, mark) = if bytes.starts_with(BYTE_ORDER_MARK) {
        (Charset::Utf8, BYTE_ORDER_MARK.len())
    } else {
        match asked.charset {
            Some(wide @ (Charset::Utf16Le | Charset::Utf16Be)) => {
                let mark = wide_mark(wide);
                if bytes.starts_with(mark) {
                    (wide, mark.len())
                } else if bytes.contains(&0) || bytes.is_empty() {
                    (wide, 0)
                } else {
                    // UTF-16 text has zero bytes in it, if only for its line breaks.
                    (Charset::Utf8, 0)
                }
            }
            Some(Charset::Latin1) => (Charset::Latin1, 0),
            Some(Charset::Utf8) | None => (Charset::Utf8, 0),
        }
    };
    let content: Cow<'_, str> = match written {
        Charset::Utf8 => std::str::from_utf8(&bytes[mark..])
            .map_err(|error| DecodeError {
                offset: mark + error.valid_up_to(),
                charset: written,
            })?
            .into(),
        Charset::Latin1 => bytes
            .iter()
            .map(|&b| char::from(b))
            .collect::<String>()
            .into(),
        Charset::Utf16Le | Charset::Utf16Be => decode_wide(bytes, mark, written)?.into(),
    };

    let breaks = content.matches('\n').count();
    let crlf = content.matches("\r\n").count();
    let found = match crlf {
        0 => LineEnding::Lf,
        _ if crlf == breaks => LineEnding::CrLf,
        _ => LineEnding::Mixed,
    };
    let line_ending = asked.line_ending.unwrap_or(found);
    let text = match asked.line_ending {
        // Every break becomes the one asked for when the file is written.
        Some(LineEnding::Cr) => {
            Text::from(content.replace("\r\n", "\n").replace('\r', "\n").as_str())
        }
        Some(_) => Text::from(content.replace("\r\n", "\n").as_str()),
        None if found == LineEnding::CrLf => Text::from(content.replace("\r\n", "\n").as_str()),
        None => Text::from(&*content),
    };
    let format = FileFormat {
        line_ending,
        byte_order_mark: asked.byte_order_mark.unwrap_or(mark > 0),
        charset: asked.charset.unwrap_or(written),
    };
    Ok((text, format))
}

fn wide_mark(charset: Charset) -> &'static [u8] {
    match charset {
        Charset::Utf16Be => b"\xFE\xFF",
        _ => b"\xFF\xFE",
    }
}

fn decode_wide(bytes: &[u8], from: usize, charset: Charset) -> Result<String, DecodeError> {
    let (pairs, rest) = bytes[from..].as_chunks::<2>();
    if !rest.is_empty() {
        return Err(DecodeError {
            offset: bytes.len() - 1,
            charset,
        });
    }
    let unit = |&pair: &[u8; 2]| match charset {
        Charset::Utf16Be => u16::from_be_bytes(pair),
        _ => u16::from_le_bytes(pair),
    };
    let mut text = String::with_capacity(pairs.len());
    let mut offset = from;
    for found in char::decode_utf16(pairs.iter().map(unit)) {
        let found = found.map_err(|_| DecodeError { offset, charset })?;
        offset += found.len_utf16() * 2;
        text.push(found);
    }
    Ok(text)
}

/// Writes `text` as the contents of a file. Pass a buffered writer. Fails, having
/// written part, if the charset cannot hold a character of the text.
pub fn encode(text: &Text, format: FileFormat, writer: &mut impl Write) -> io::Result<()> {
    if format.byte_order_mark {
        match format.charset {
            Charset::Utf8 => writer.write_all(BYTE_ORDER_MARK)?,
            Charset::Latin1 => {}
            wide => writer.write_all(wide_mark(wide))?,
        }
    }
    let end = match format.line_ending {
        LineEnding::CrLf => "\r\n",
        LineEnding::Cr => "\r",
        LineEnding::Lf | LineEnding::Mixed => "\n",
    };
    for chunk in text.chunks() {
        if end == "\n" {
            write_str(chunk, format.charset, writer)?;
            continue;
        }
        for (index, line) in chunk.split('\n').enumerate() {
            if index > 0 {
                write_str(end, format.charset, writer)?;
            }
            write_str(line, format.charset, writer)?;
        }
    }
    Ok(())
}

fn write_str(text: &str, charset: Charset, writer: &mut impl Write) -> io::Result<()> {
    match charset {
        Charset::Utf8 => writer.write_all(text.as_bytes()),
        Charset::Latin1 => {
            let bytes: Result<Vec<u8>, _> = text
                .chars()
                .map(|c| {
                    u8::try_from(c).map_err(|_| {
                        let why = format!("Latin-1, which .editorconfig asks for, has no {c:?}");
                        io::Error::new(io::ErrorKind::InvalidData, why)
                    })
                })
                .collect();
            writer.write_all(&bytes?)
        }
        Charset::Utf16Le => text
            .encode_utf16()
            .try_for_each(|unit| writer.write_all(&unit.to_le_bytes())),
        Charset::Utf16Be => text
            .encode_utf16()
            .try_for_each(|unit| writer.write_all(&unit.to_be_bytes())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &Text, format: FileFormat) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        encode(text, format, &mut bytes).map(|()| bytes)
    }

    #[test]
    fn what_is_asked_for_is_read_and_written_back() {
        let asked = |charset, line_ending| AskedFormat {
            line_ending,
            charset: Some(charset),
            byte_order_mark: None,
        };
        // Each charset gives back the bytes it read.
        for (charset, bytes) in [
            (Charset::Latin1, &b"caf\xe9\r\n"[..]),
            (Charset::Utf16Le, &b"\xff\xfea\0\xe9\0\n\0"[..]),
            (Charset::Utf16Be, &b"\0a\xd8\x3d\xde\x00\0\n"[..]),
        ] {
            let (text, format) = decode_as(bytes, asked(charset, None)).unwrap();
            assert_eq!(written(&text, format).unwrap(), bytes, "{charset:?}");
        }
        // Line breaks of any kind become the ones asked for.
        let (text, format) =
            decode_as(b"a\r\nb\rc\n", asked(Charset::Utf8, Some(LineEnding::Cr))).unwrap();
        assert_eq!(written(&text, format).unwrap(), b"a\rb\rc\r");
        let (text, format) =
            decode_as(b"a\r\nb\n", asked(Charset::Utf8, Some(LineEnding::Lf))).unwrap();
        assert_eq!(written(&text, format).unwrap(), b"a\nb\n");
        // A UTF-8 file in a UTF-16 project is read as it is, and converted.
        let (text, format) = decode_as(b"ab\n", asked(Charset::Utf16Le, None)).unwrap();
        assert_eq!(written(&text, format).unwrap(), b"a\0b\0\n\0");
        let latin = asked(Charset::Latin1, None).new_file();
        assert!(written(&Text::from("\u{100}"), latin).is_err());
        let failed = decode_as(b"\xff\xfea", asked(Charset::Utf16Le, None)).unwrap_err();
        assert_eq!(failed.to_string(), "not valid UTF-16LE at byte 2");
    }
}
