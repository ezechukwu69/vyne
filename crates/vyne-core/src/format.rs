//! Turning file contents into text and back without changing them.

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
    /// Both occur. The buffer holds the file's bytes unchanged.
    Mixed,
}

/// What must be remembered about a file to write it back as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileFormat {
    pub line_ending: LineEnding,
    pub byte_order_mark: bool,
}

/// The file is not valid UTF-8. Loading it anyway would damage it on save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// Offset in the file of the first invalid byte.
    pub offset: usize,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not valid UTF-8 at byte {}", self.offset)
    }
}

impl Error for DecodeError {}

/// Reads the contents of a file.
pub fn decode(bytes: &[u8]) -> Result<(Text, FileFormat), DecodeError> {
    let byte_order_mark = bytes.starts_with(BYTE_ORDER_MARK);
    let skipped = if byte_order_mark {
        BYTE_ORDER_MARK.len()
    } else {
        0
    };
    let content = std::str::from_utf8(&bytes[skipped..]).map_err(|error| DecodeError {
        offset: skipped + error.valid_up_to(),
    })?;

    let breaks = content.matches('\n').count();
    let crlf = content.matches("\r\n").count();
    let line_ending = match crlf {
        0 => LineEnding::Lf,
        _ if crlf == breaks => LineEnding::CrLf,
        _ => LineEnding::Mixed,
    };
    let text = match line_ending {
        LineEnding::CrLf => Text::from(content.replace("\r\n", "\n").as_str()),
        LineEnding::Lf | LineEnding::Mixed => Text::from(content),
    };
    let format = FileFormat {
        line_ending,
        byte_order_mark,
    };
    Ok((text, format))
}

/// Writes `text` as the contents of a file. Pass a buffered writer.
pub fn encode(text: &Text, format: FileFormat, writer: &mut impl Write) -> io::Result<()> {
    if format.byte_order_mark {
        writer.write_all(BYTE_ORDER_MARK)?;
    }
    for chunk in text.chunks() {
        if format.line_ending == LineEnding::CrLf {
            for (index, line) in chunk.split('\n').enumerate() {
                if index > 0 {
                    writer.write_all(b"\r\n")?;
                }
                writer.write_all(line.as_bytes())?;
            }
        } else {
            writer.write_all(chunk.as_bytes())?;
        }
    }
    Ok(())
}
