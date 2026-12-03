//! Pictures for both renderers: what a file is (its format and size, read from the
//! header alone, so nothing is decoded here) and whether it may be loaded at all. The
//! window hands the file to GPUI, which decodes it; the terminal sends a PNG file as it
//! is to a terminal that speaks the Kitty graphics protocol, and says what the file is
//! otherwise. See `docs/features/images.md`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// The most bytes of a file that is loaded for a picture.
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// The most pixels a picture has: 64 megapixels is 256 MB once decoded.
pub const MAX_PIXELS: u64 = 64_000_000;
/// The most bytes of a PNG sent to a terminal, which holds it in memory too.
pub const MAX_TERMINAL_BYTES: u64 = 8 * 1024 * 1024;
/// How much of a file is read to find its size: a JPEG's lies after its metadata.
const HEADER: usize = 256 * 1024;
/// The rows of a picture whose attributes do not say.
pub const ROWS: u32 = 12;

/// Extensions of the files opened as pictures.
pub const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Whether the file of this name is a picture, going by its extension.
#[must_use]
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
}

impl Format {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::Webp => "WebP",
            Self::Bmp => "BMP",
        }
    }
}

/// What a file is, found without decoding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

impl Info {
    /// One line that says what the picture is, for where it cannot be drawn.
    #[must_use]
    pub fn describe(&self) -> String {
        format!(
            "{} {}×{}, {}",
            self.format.name(),
            self.width,
            self.height,
            size(self.bytes)
        )
    }
}

/// A size in bytes as people read it.
#[must_use]
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..0x10_0000 => format!("{:.1} KiB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MiB", bytes as f64 / 1_048_576.0),
    }
}

fn be16(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes([
        *bytes.get(at)?,
        *bytes.get(at + 1)?,
    ])))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(be16(bytes, at)? << 16 | be16(bytes, at + 2)?)
}

fn le(bytes: &[u8], at: usize, count: usize) -> Option<u32> {
    let part = bytes.get(at..at + count)?;
    Some(
        part.iter()
            .rev()
            .fold(0, |sum, &byte| sum << 8 | u32::from(byte)),
    )
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    while at + 9 <= bytes.len() {
        if bytes[at] != 0xff {
            return None;
        }
        let marker = bytes[at + 1];
        if marker == 0xff {
            at += 1;
            continue;
        }
        // Frame headers: all of C0 to CF but the tables C4, C8 and CC.
        if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return Some((be16(bytes, at + 7)?, be16(bytes, at + 5)?));
        }
        at += 2 + be16(bytes, at + 2)? as usize;
    }
    None
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8 " => Some((le(bytes, 26, 2)? & 0x3fff, le(bytes, 28, 2)? & 0x3fff)),
        b"VP8L" => {
            let bits = le(bytes, 21, 4)?;
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => Some((le(bytes, 24, 3)? + 1, le(bytes, 27, 3)? + 1)),
        _ => None,
    }
}

/// The format and pixel size that the start of a file says, if it is one of ours.
#[must_use]
pub fn header(bytes: &[u8]) -> Option<(Format, u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR") {
        return Some((Format::Png, be32(bytes, 16)?, be32(bytes, 20)?));
    }
    if bytes.starts_with(b"\xff\xd8") {
        return jpeg(bytes).map(|(w, h)| (Format::Jpeg, w, h));
    }
    if bytes.starts_with(b"GIF8") {
        return Some((Format::Gif, le(bytes, 6, 2)?, le(bytes, 8, 2)?));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return webp(bytes).map(|(w, h)| (Format::Webp, w, h));
    }
    if bytes.starts_with(b"BM") {
        let height = le(bytes, 22, 4)? as i32;
        return Some((Format::Bmp, le(bytes, 18, 4)?, height.unsigned_abs()));
    }
    None
}

fn read_info(path: &Path) -> Result<Info, String> {
    let file = std::fs::File::open(path).map_err(|why| why.to_string())?;
    let bytes = file.metadata().map_err(|why| why.to_string())?.len();
    if bytes > MAX_BYTES {
        return Err(format!(
            "{} is too big to show, over {}",
            size(bytes),
            size(MAX_BYTES)
        ));
    }
    let mut start = Vec::new();
    file.take(HEADER as u64)
        .read_to_end(&mut start)
        .map_err(|why| why.to_string())?;
    let Some((format, width, height)) = header(&start) else {
        return Err("not a picture Vyne knows (PNG, JPEG, GIF, WebP or BMP)".to_owned());
    };
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!(
            "{width}×{height} pixels is too many to show, over {MAX_PIXELS}"
        ));
    }
    Ok(Info {
        format,
        width,
        height,
        bytes,
    })
}

type Stamp = (Option<SystemTime>, Option<u64>);
type Probed = (Stamp, Result<Info, String>);

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok();
    (
        meta.as_ref().and_then(|meta| meta.modified().ok()),
        meta.map(|meta| meta.len()),
    )
}

/// Which pictures were looked at, and what was found. Painting asks on every frame, and
/// a file is read again only when it has changed.
fn cache() -> &'static Mutex<HashMap<PathBuf, Probed>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<PathBuf, Probed>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// What the file at `path` is, or why it cannot be shown.
pub fn probe(path: &Path) -> Result<Info, String> {
    let now = stamp(path);
    let mut known = cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((then, result)) = known.get(path)
        && *then == now
    {
        return result.clone();
    }
    let result = read_info(path);
    // A picture is only a path and a line: this holds as many as are on screen.
    if known.len() >= 256 {
        known.clear();
    }
    known.insert(path.to_owned(), (now, result.clone()));
    result
}

type Kept = (PathBuf, Stamp, Arc<Vec<u8>>);

/// The bytes of a PNG file, for a terminal that takes it as it is. The last one read is
/// kept, so that a picture that has not changed is not read on every frame.
pub fn png_for_terminal(path: &Path) -> Result<Arc<Vec<u8>>, String> {
    static LAST: Mutex<Option<Kept>> = Mutex::new(None);
    let info = probe(path)?;
    if info.format != Format::Png {
        return Err(format!("{} is not drawn in a terminal", info.format.name()));
    }
    if info.bytes > MAX_TERMINAL_BYTES {
        return Err(format!(
            "{} is too big for a terminal, over {}",
            size(info.bytes),
            size(MAX_TERMINAL_BYTES)
        ));
    }
    let now = stamp(path);
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((was, then, bytes)) = last.as_ref()
        && was == path
        && *then == now
    {
        return Ok(bytes.clone());
    }
    let bytes = Arc::new(std::fs::read(path).map_err(|why| why.to_string())?);
    *last = Some((path.to_owned(), now, bytes.clone()));
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes
    }

    #[test]
    fn headers_give_the_format_and_size() {
        assert_eq!(header(&png(800, 600)), Some((Format::Png, 800, 600)));
        let mut gif = b"GIF89a".to_vec();
        gif.extend([64, 0, 32, 0]);
        assert_eq!(header(&gif), Some((Format::Gif, 64, 32)));
        // An APP0 segment of 4 bytes, then a frame header of 100 high and 200 wide.
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 100, 0, 200, 1, 0, 0,
        ];
        assert_eq!(header(&jpeg), Some((Format::Jpeg, 200, 100)));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\n\0\0\0\0\0\0\0".to_vec();
        webp.extend([9, 1, 0, 19, 0, 0]);
        assert_eq!(header(&webp), Some((Format::Webp, 266, 20)));
        let mut bmp = b"BM".to_vec();
        bmp.extend([0; 16]);
        bmp.extend(30u32.to_le_bytes());
        bmp.extend((-20i32).to_le_bytes());
        assert_eq!(header(&bmp), Some((Format::Bmp, 30, 20)));
        assert_eq!(header(b"just text, not a picture at all"), None);
    }

    #[test]
    fn files_over_the_limits_are_refused_and_changes_are_seen() {
        let dir = std::env::temp_dir().join(format!("vyne-image-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        std::fs::write(&path, png(10, 20)).unwrap();
        assert_eq!(probe(&path).unwrap().describe(), "PNG 10×20, 24 B");
        std::fs::write(&path, png(10_000, 10_000)).unwrap();
        assert!(probe(&path).unwrap_err().contains("too many"));
        std::fs::write(&path, b"not a picture").unwrap();
        assert!(probe(&path).is_err());
        assert!(probe(&dir.join("missing.png")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(is_image(Path::new("/x/Photo.JPG")) && !is_image(Path::new("/x/a.rs")));
    }
}
