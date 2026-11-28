//! Wire format and transport experiments: length-prefixed messages over a local
//! Unix socket that only its owner can reach.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
enum Message {
    Hello {
        protocol: u32,
        client: String,
        capabilities: Vec<String>,
    },
    Key {
        window: u64,
        key: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
    },
    View(View),
    Text {
        buffer: u64,
        version: u64,
        text: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct View {
    window: u64,
    version: u64,
    first_line: u64,
    lines: Vec<Vec<Span>>,
    cursors: Vec<(u64, u64)>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Span {
    text: String,
    face: u16,
}

#[derive(Clone, Copy, Debug)]
enum Format {
    Json,
    MessagePack,
    Postcard,
}

const FORMATS: [Format; 3] = [Format::Json, Format::MessagePack, Format::Postcard];

impl Format {
    fn encode<T: Serialize>(self, value: &T) -> Vec<u8> {
        match self {
            Format::Json => serde_json::to_vec(value).unwrap(),
            // Field names are kept, so fields can be added later.
            Format::MessagePack => rmp_serde::to_vec_named(value).unwrap(),
            Format::Postcard => postcard::to_stdvec(value).unwrap(),
        }
    }
    fn decode<T: DeserializeOwned>(self, bytes: &[u8]) -> Result<T, String> {
        match self {
            Format::Json => serde_json::from_slice(bytes).map_err(|e| e.to_string()),
            Format::MessagePack => rmp_serde::from_slice(bytes).map_err(|e| e.to_string()),
            Format::Postcard => postcard::from_bytes(bytes).map_err(|e| e.to_string()),
        }
    }
}

/// Larger frames are refused before any memory is reserved for them.
const MAX_FRAME: usize = 16 * 1024 * 1024;

fn write_frame(stream: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    stream.write_all(&frame)
}

fn read_frame(stream: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut payload = vec![0; length];
    stream.read_exact(&mut payload)?;
    Ok(payload)
}

fn samples() -> Vec<(&'static str, Message)> {
    let line = |n: u64| {
        vec![
            Span {
                text: "    let ".into(),
                face: 1,
            },
            Span {
                text: format!("value_{n}"),
                face: 2,
            },
            Span {
                text: " = compute(input, options); ".into(),
                face: 0,
            },
            Span {
                text: "// explain the call".into(),
                face: 3,
            },
        ]
    };
    vec![
        (
            "key",
            Message::Key {
                window: 1,
                key: "x".into(),
                ctrl: true,
                alt: false,
                shift: false,
            },
        ),
        (
            "view 60 lines",
            Message::View(View {
                window: 1,
                version: 7,
                first_line: 100,
                lines: (0..60).map(line).collect(),
                cursors: vec![(120, 8)],
            }),
        ),
        (
            "text 1 MB",
            Message::Text {
                buffer: 1,
                version: 1,
                text: "fn main() { println!(\"héllo\"); }\n".repeat(28_000),
            },
        ),
    ]
}

fn percentiles(mut samples: Vec<Duration>) -> String {
    samples.sort_unstable();
    let at = |p: f64| samples[((samples.len() - 1) as f64 * p).round() as usize];
    format!(
        "p50={:>8.1?} p99={:>8.1?} p99.9={:>8.1?} max={:>8.1?}",
        at(0.50),
        at(0.99),
        at(0.999),
        samples[samples.len() - 1]
    )
}

fn codec() {
    println!("## Encode and decode (mean of repeated runs)");
    for (name, message) in samples() {
        let runs = if name.starts_with("text") {
            300
        } else {
            20_000
        };
        for format in FORMATS {
            let bytes = format.encode(&message);
            let t = Instant::now();
            for _ in 0..runs {
                std::hint::black_box(format.encode(std::hint::black_box(&message)));
            }
            let encode = t.elapsed() / runs;
            let t = Instant::now();
            for _ in 0..runs {
                let decoded: Message = format.decode(std::hint::black_box(&bytes)).unwrap();
                std::hint::black_box(decoded);
            }
            let decode = t.elapsed() / runs;
            assert_eq!(format.decode::<Message>(&bytes).unwrap(), message);
            println!(
                "{name:<14} {format:<12?} {:>8} bytes  encode {encode:>9.1?}  decode {decode:>9.1?}",
                bytes.len()
            );
        }
    }
}

/// A key goes to the server; a view update comes back.
fn round_trip(socket: &Path) {
    println!("## Round trip over the socket: key in, 60-line view out");
    let key = samples().remove(0).1;
    let view = samples().remove(1).1;
    for format in FORMATS {
        let _ = fs::remove_file(socket);
        let listener = UnixListener::bind(socket).unwrap();
        let reply = view.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            while let Ok(frame) = read_frame(&mut stream) {
                let message: Message = format.decode(&frame).unwrap();
                assert!(matches!(message, Message::Key { .. }));
                write_frame(&mut stream, &format.encode(&reply)).unwrap();
            }
        });
        let mut stream = UnixStream::connect(socket).unwrap();
        for gap in [Duration::ZERO, Duration::from_millis(5)] {
            let count = if gap.is_zero() { 20_000 } else { 1_000 };
            let times = (0..count)
                .map(|_| {
                    thread::sleep(gap);
                    let t = Instant::now();
                    write_frame(&mut stream, &format.encode(&key)).unwrap();
                    let reply: Message = format.decode(&read_frame(&mut stream).unwrap()).unwrap();
                    std::hint::black_box(reply);
                    t.elapsed()
                })
                .collect();
            let pace = if gap.is_zero() {
                "back to back"
            } else {
                "5 ms apart"
            };
            println!("{format:<12?} {pace:<12} {}", percentiles(times));
        }
        drop(stream);
        server.join().unwrap();
    }
}

/// The shapes an older and a newer program might use for the same message.
#[derive(Serialize, Deserialize, Debug)]
struct Old {
    window: u64,
    key: String,
}

#[derive(Serialize, Deserialize, Debug)]
struct New {
    window: u64,
    #[serde(default)]
    repeat: Option<u32>,
    key: String,
}

#[derive(Serialize, Deserialize, Debug)]
enum OldKind {
    Key,
}

#[derive(Serialize, Deserialize, Debug)]
enum NewKind {
    Key,
    Paste,
}

fn evolution() {
    println!("## Compatibility between versions");
    for format in FORMATS {
        let new = format.encode(&New {
            window: 3,
            repeat: Some(2),
            key: "x".into(),
        });
        let old = format.encode(&Old {
            window: 3,
            key: "x".into(),
        });
        let describe = |ok: bool| if ok { "correct" } else { "FAILS" };
        let old_reads_new = format
            .decode::<Old>(&new)
            .is_ok_and(|m| m.window == 3 && m.key == "x");
        let new_reads_old = format
            .decode::<New>(&old)
            .is_ok_and(|m| m.window == 3 && m.key == "x" && m.repeat.is_none());
        let unknown_variant = format.decode::<OldKind>(&format.encode(&NewKind::Paste));
        let known_variant = format
            .decode::<OldKind>(&format.encode(&NewKind::Key))
            .is_ok();
        println!(
            "{format:<12?} old reads added field: {:<8} new reads missing field: {:<8} old reads known variant: {:<8} old reads unknown variant: {}",
            describe(old_reads_new),
            describe(new_reads_old),
            describe(known_variant),
            if unknown_variant.is_err() {
                "rejected"
            } else {
                "ACCEPTED"
            }
        );
    }
}

fn transport(directory: &Path) {
    println!("## Transport checks");
    let socket = directory.join("check.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    println!(
        "directory mode {:o}, socket mode {:o}",
        mode(directory),
        mode(&socket)
    );
    println!(
        "the per-user temporary directory path is {} bytes",
        std::env::temp_dir().as_os_str().len()
    );

    // A client that never reads: how much can be written before the writer blocks?
    let client = UnixStream::connect(&socket).unwrap();
    let (mut server_side, _) = listener.accept().unwrap();
    server_side.set_nonblocking(true).unwrap();
    let chunk = [0_u8; 1024];
    let mut buffered = 0;
    loop {
        match server_side.write(&chunk) {
            Ok(n) => buffered += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(e) => panic!("{e}"),
        }
    }
    println!("a client that stops reading blocks the writer after {buffered} bytes");
    drop(client);

    let (mut a, mut b) = UnixStream::pair().unwrap();
    a.write_all(&u32::MAX.to_le_bytes()).unwrap();
    println!("4 GB length prefix: {}", read_frame(&mut b).unwrap_err());

    for length in [90, 103, 104, 200] {
        let base = directory.as_os_str().len() + 1;
        if length <= base {
            continue;
        }
        let path = directory.join("s".repeat(length - base));
        match UnixListener::bind(&path) {
            Ok(_) => println!("socket path of {length} bytes: binds"),
            Err(e) => println!("socket path of {length} bytes: {e}"),
        }
        let _ = fs::remove_file(path);
    }
}

fn main() {
    // The per-user temporary directory: Unix socket paths have a small length limit.
    let directory = std::env::temp_dir().join(format!("vyne-spike-{}", std::process::id()));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&directory)
        .unwrap();
    codec();
    round_trip(&directory.join("rt.sock"));
    evolution();
    transport(&directory);
    fs::remove_dir_all(&directory).unwrap();
}
