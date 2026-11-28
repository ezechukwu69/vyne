//! Frames: a length of four bytes, least significant first, then a message in
//! MessagePack with field names.

use std::error::Error;
use std::fmt;
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

/// The most bytes of one message.
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

/// How deeply a message may nest.
const MAX_DEPTH: usize = 64;

#[derive(Debug)]
pub enum FrameError {
    Io(io::Error),
    /// A message longer than [`MAX_FRAME`]. Nothing after it can be read.
    TooLong(usize),
    /// Not the message expected. The frames after it can still be read.
    Unreadable(String),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::TooLong(length) => write!(f, "a message of {length} bytes is too long"),
            Self::Unreadable(why) => write!(f, "unreadable message: {why}"),
        }
    }
}

impl Error for FrameError {}

impl From<io::Error> for FrameError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// A message as the bytes of its frame, without the length.
pub fn encode(message: &impl Serialize) -> Result<Vec<u8>, FrameError> {
    let bytes = rmp_serde::to_vec_named(message)
        .map_err(|error| FrameError::Unreadable(error.to_string()))?;
    if bytes.len() > MAX_FRAME {
        return Err(FrameError::TooLong(bytes.len()));
    }
    Ok(bytes)
}

/// The message that the bytes of a frame hold, all of them.
pub fn decode<'a, T: Deserialize<'a>>(bytes: &[u8]) -> Result<T, FrameError> {
    let mut rest = bytes;
    let mut deserializer = rmp_serde::Deserializer::new(&mut rest);
    deserializer.set_max_depth(MAX_DEPTH);
    let message = T::deserialize(&mut deserializer)
        .map_err(|error| FrameError::Unreadable(error.to_string()))?;
    if !rest.is_empty() {
        return Err(FrameError::Unreadable("bytes follow it".to_owned()));
    }
    Ok(message)
}

pub fn write_frame(writer: &mut impl Write, message: &impl Serialize) -> Result<(), FrameError> {
    let bytes = encode(message)?;
    let length = u32::try_from(bytes.len()).expect("the limit fits");
    // One write, so that a frame is not sent in two small packets.
    let mut frame = Vec::with_capacity(4 + bytes.len());
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(&bytes);
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

/// The bytes of the next frame, or `None` if the other side closed between frames.
pub fn read_frame(reader: &mut impl Read) -> Result<Option<Vec<u8>>, FrameError> {
    let mut length = [0; 4];
    let mut read = 0;
    while read < length.len() {
        match reader.read(&mut length[read..]) {
            Ok(0) if read == 0 => return Ok(None),
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(more) => read += more,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(FrameError::TooLong(length));
    }
    // Room grows as bytes arrive, so a length alone costs nothing.
    let mut bytes = Vec::new();
    reader.take(length as u64).read_to_end(&mut bytes)?;
    if bytes.len() < length {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
    }
    Ok(Some(bytes))
}
