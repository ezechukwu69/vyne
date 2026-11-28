//! Compares Zed's rope with ropey 1.6.1 and 2.0.0-beta.1 for what Vyne needs: a
//! correct text buffer whose snapshots can be read on other threads while it is
//! edited.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::File;
use std::io::{BufReader, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ropey2::LineType;

/// Counts live heap bytes, to compare memory use.
struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ropey1::Rope>();
    assert_send_sync::<ropey2::Rope>();
    assert_send_sync::<zed_rope::Rope>();
};

/// Deterministic pseudo-random numbers (xorshift).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// The operations the spike needs, in byte offsets, over any of the ropes.
trait Buffer: Clone + Send + Sync + 'static {
    const NAME: &'static str;
    /// Whether a CR that is not followed by LF ends a line.
    const LONE_CR_ENDS_LINE: bool = true;
    fn load(path: &str) -> Self;
    fn from_text(text: &str) -> Self;
    fn bytes_len(&self) -> usize;
    fn insert_at(&mut self, byte: usize, text: &str);
    fn remove_range(&mut self, start: usize, end: usize);
    fn floor_boundary(&self, byte: usize) -> usize;
    fn text(&self) -> String;
    /// Line number, counting as `LONE_CR_ENDS_LINE` says.
    fn line_of(&self, byte: usize) -> usize;
    fn utf16_of(&self, byte: usize) -> usize;
    fn line_count(&self) -> usize;
}

impl Buffer for ropey1::Rope {
    const NAME: &'static str = "ropey 1.6.1";
    fn load(path: &str) -> Self {
        Self::from_reader(BufReader::new(File::open(path).unwrap())).unwrap()
    }
    fn from_text(text: &str) -> Self {
        Self::from_str(text)
    }
    fn bytes_len(&self) -> usize {
        self.len_bytes()
    }
    fn insert_at(&mut self, byte: usize, text: &str) {
        let at = self.byte_to_char(byte);
        self.insert(at, text);
    }
    fn remove_range(&mut self, start: usize, end: usize) {
        let range = self.byte_to_char(start)..self.byte_to_char(end);
        self.remove(range);
    }
    fn floor_boundary(&self, byte: usize) -> usize {
        self.char_to_byte(self.byte_to_char(byte))
    }
    fn text(&self) -> String {
        self.to_string()
    }
    fn line_of(&self, byte: usize) -> usize {
        self.byte_to_line(byte)
    }
    fn utf16_of(&self, byte: usize) -> usize {
        self.char_to_utf16_cu(self.byte_to_char(byte))
    }
    fn line_count(&self) -> usize {
        self.len_lines()
    }
}

impl Buffer for ropey2::Rope {
    const NAME: &'static str = "ropey 2.0.0-beta.1";
    fn load(path: &str) -> Self {
        Self::from_reader(BufReader::new(File::open(path).unwrap())).unwrap()
    }
    fn from_text(text: &str) -> Self {
        Self::from_str(text)
    }
    fn bytes_len(&self) -> usize {
        self.len()
    }
    fn insert_at(&mut self, byte: usize, text: &str) {
        self.insert(byte, text);
    }
    fn remove_range(&mut self, start: usize, end: usize) {
        self.remove(start..end);
    }
    fn floor_boundary(&self, byte: usize) -> usize {
        self.char_to_byte_idx(self.byte_to_char_idx(byte))
    }
    fn text(&self) -> String {
        self.to_string()
    }
    fn line_of(&self, byte: usize) -> usize {
        self.byte_to_line_idx(byte, LineType::LF_CR)
    }
    fn utf16_of(&self, byte: usize) -> usize {
        self.byte_to_utf16_idx(byte)
    }
    fn line_count(&self) -> usize {
        self.len_lines(LineType::LF_CR)
    }
}

impl Buffer for zed_rope::Rope {
    const NAME: &'static str = "zed rope";
    const LONE_CR_ENDS_LINE: bool = false;
    fn load(path: &str) -> Self {
        Self::from(std::fs::read_to_string(path).unwrap())
    }
    fn from_text(text: &str) -> Self {
        Self::from(text)
    }
    fn bytes_len(&self) -> usize {
        self.len()
    }
    fn insert_at(&mut self, byte: usize, text: &str) {
        self.replace(byte..byte, text);
    }
    fn remove_range(&mut self, start: usize, end: usize) {
        self.replace(start..end, "");
    }
    fn floor_boundary(&self, byte: usize) -> usize {
        self.floor_char_boundary(byte)
    }
    fn text(&self) -> String {
        self.to_string()
    }
    fn line_of(&self, byte: usize) -> usize {
        self.offset_to_point(byte).row as usize
    }
    fn utf16_of(&self, byte: usize) -> usize {
        self.offset_to_offset_utf16(byte).0
    }
    fn line_count(&self) -> usize {
        self.max_point().row as usize + 1
    }
}

/// Reference answer for `line_of`: LF and CRLF each end one line, and so does a
/// lone CR if `lone_cr` is set.
fn reference_line(text: &str, byte: usize, lone_cr: bool) -> usize {
    let bytes = text.as_bytes();
    (0..byte)
        .filter(|&i| {
            bytes[i] == b'\n' || (lone_cr && bytes[i] == b'\r' && bytes.get(i + 1) != Some(&b'\n'))
        })
        .count()
}

/// Random edits checked against a `String`.
fn differential<B: Buffer>(seeds: u64, steps: usize) {
    const PIECES: [&str; 12] = [
        "a", "xyz ", "\n", "\r\n", "\r", "é", "漢字", "🦀", "e\u{301}", "\u{2028}", "\t", "",
    ];
    let mut checks = 0;
    for seed in 1..=seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut model = String::new();
        let mut rope = B::from_text("");
        for step in 0..steps {
            let mut at = rng.below(model.len() + 1);
            while !model.is_char_boundary(at) {
                at -= 1;
            }
            assert_eq!(rope.floor_boundary(at), at);
            if rng.below(3) == 0 {
                let mut end = (at + rng.below(40)).min(model.len());
                while !model.is_char_boundary(end) {
                    end -= 1;
                }
                let end = end.max(at);
                model.replace_range(at..end, "");
                rope.remove_range(at, end);
            } else {
                let piece = PIECES[rng.below(PIECES.len())]
                    .repeat(1 + rng.below(if step % 97 == 0 { 800 } else { 4 }));
                model.insert_str(at, &piece);
                rope.insert_at(at, &piece);
            }
            let mut probe = rng.below(model.len() + 1);
            while !model.is_char_boundary(probe) {
                probe -= 1;
            }
            assert_eq!(rope.bytes_len(), model.len(), "seed {seed} step {step}");
            assert_eq!(
                rope.line_of(probe),
                reference_line(&model, probe, B::LONE_CR_ENDS_LINE),
                "line, seed {seed} step {step} byte {probe}"
            );
            assert_eq!(
                rope.utf16_of(probe),
                model[..probe].encode_utf16().count(),
                "utf16, seed {seed} step {step}"
            );
            if step % 50 == 0 {
                assert_eq!(rope.text(), model, "text, seed {seed} step {step}");
                checks += 1;
            }
        }
        assert_eq!(rope.text(), model, "final text, seed {seed}");
    }
    println!(
        "{:<20} differential: {} edits matched String, {checks} full-text checks",
        B::NAME,
        seeds as usize * steps
    );
}

fn percentiles(mut samples: Vec<Duration>) -> String {
    samples.sort_unstable();
    let at = |p: f64| samples[((samples.len() - 1) as f64 * p).round() as usize];
    format!(
        "p50={:.1?} p99={:.1?} max={:.1?}",
        at(0.50),
        at(0.99),
        samples[samples.len() - 1]
    )
}

fn random_edit<B: Buffer>(rope: &mut B, rng: &mut Rng) -> Duration {
    let at = rope.floor_boundary(rng.below(rope.bytes_len()));
    let remove = rng.below(4) == 0;
    let end = rope.floor_boundary((at + 20).min(rope.bytes_len()));
    let t = Instant::now();
    if remove {
        rope.remove_range(at, end);
    } else {
        rope.insert_at(at, "edit\n");
    }
    t.elapsed()
}

fn bench<B: Buffer>(path: &str) {
    println!("--- {}", B::NAME);
    let before = LIVE.load(Ordering::Relaxed);
    let t = Instant::now();
    let mut rope = B::load(path);
    println!(
        "load {} MB from file        : {:.0?}, heap {} MB, {} lines",
        rope.bytes_len() / 1_000_000,
        t.elapsed(),
        (LIVE.load(Ordering::Relaxed) - before) / 1_000_000,
        rope.line_count()
    );

    let clones = (0..10_000)
        .map(|_| {
            let t = Instant::now();
            let snapshot = std::hint::black_box(rope.clone());
            let took = t.elapsed();
            drop(snapshot);
            took
        })
        .collect();
    println!("snapshot (clone)            : {}", percentiles(clones));

    let mut rng = Rng(42);
    let edits = (0..100_000)
        .map(|_| random_edit(&mut rope, &mut rng))
        .collect();
    println!("random edit                 : {}", percentiles(edits));

    // Worst case for memory and latency: a snapshot is kept before every edit.
    let before = LIVE.load(Ordering::Relaxed);
    let mut snapshots = Vec::with_capacity(10_000);
    let edits = (0..10_000)
        .map(|_| {
            snapshots.push(rope.clone());
            random_edit(&mut rope, &mut rng)
        })
        .collect();
    println!(
        "edit with snapshots held    : {}, +{} bytes per retained version",
        percentiles(edits),
        (LIVE.load(Ordering::Relaxed) - before) / 10_000
    );
    drop(snapshots);

    let lookups = (0..100_000)
        .map(|_| {
            let at = rope.floor_boundary(rng.below(rope.bytes_len()));
            let t = Instant::now();
            std::hint::black_box((rope.line_of(at), rope.utf16_of(at)));
            t.elapsed()
        })
        .collect();
    println!("byte to line and UTF-16     : {}", percentiles(lookups));

    // Readers scan snapshots while the owner keeps editing.
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let (tx, rx) = mpsc::sync_channel::<(B, usize)>(1);
            let handle = thread::spawn(move || {
                let mut verified = 0;
                for (snapshot, expected_len) in rx {
                    assert_eq!(snapshot.text().len(), expected_len);
                    verified += 1;
                }
                verified
            });
            (tx, handle)
        })
        .collect();
    let mut during = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        for (tx, _) in &readers {
            let _ = tx.try_send((rope.clone(), rope.bytes_len()));
        }
        during.push(random_edit(&mut rope, &mut rng));
    }
    let verified: usize = readers
        .into_iter()
        .map(|(tx, handle)| {
            drop(tx);
            handle.join().expect("reader failed")
        })
        .sum();
    println!(
        "edit while 4 threads read   : {}, {verified} snapshots verified",
        percentiles(during)
    );
}

/// Applying many edits at once, as replace-all or multiple cursors would: one
/// `replace` call per edit against one pass of a cursor over the old rope.
fn batched_edits() {
    const EDITS: usize = 10_000;
    let line = "    let value = compute(input, \"héllo 🦀\"); // a line of source\n";
    let lines = 100_000_000 / line.len();
    let original = zed_rope::Rope::from(line.repeat(lines).as_str());
    let column = line.find("value").unwrap();
    let ranges: Vec<_> = (0..EDITS)
        .map(|i| {
            let start = i * (lines / EDITS) * line.len() + column;
            start..start + "value".len()
        })
        .collect();

    for run in 1..=3 {
        let t = Instant::now();
        let mut one_by_one = original.clone();
        // From the end, so that earlier ranges stay valid.
        for range in ranges.iter().rev() {
            one_by_one.replace(range.clone(), "result");
        }
        let separate = t.elapsed();

        let t = Instant::now();
        let mut batched = zed_rope::Rope::new();
        let mut cursor = original.cursor(0);
        for range in &ranges {
            batched.append(cursor.slice(range.start));
            batched.push("result");
            cursor.seek_forward(range.end);
        }
        batched.append(cursor.suffix());
        let one_pass = t.elapsed();

        assert_eq!(batched.len(), original.len() + EDITS);
        assert_eq!(batched.to_string(), one_by_one.to_string());
        println!(
            "zed rope, {EDITS} edits in {} MB, run {run}: separate={separate:.1?} one pass={one_pass:.1?}",
            original.len() / 1_000_000
        );
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("batch") {
        return batched_edits();
    }
    differential::<ropey1::Rope>(200, 600);
    differential::<ropey2::Rope>(200, 600);
    differential::<zed_rope::Rope>(200, 600);

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/spikes/ropey-100mb.txt"
    );
    let mut file = std::io::BufWriter::new(File::create(path).unwrap());
    let line = "    let value = compute(input, \"héllo 🦀\"); // a line of source\n";
    for _ in 0..(100_000_000 / line.len()) {
        file.write_all(line.as_bytes()).unwrap();
    }
    file.flush().unwrap();
    bench::<ropey1::Rope>(path);
    bench::<ropey2::Rope>(path);
    bench::<zed_rope::Rope>(path);
    std::fs::remove_file(path).unwrap();

    // Tree-sitter counts only LF as a row break; LSP also counts a lone CR.
    let mixed = ropey2::Rope::from_str("a\rb\nc");
    println!(
        "--- ropey 2 tracks both line kinds: LF lines={} LF_CR lines={}",
        mixed.len_lines(LineType::LF),
        mixed.len_lines(LineType::LF_CR)
    );
}
