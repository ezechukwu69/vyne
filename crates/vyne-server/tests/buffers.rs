//! Killing and saving buffers through a running server, with real files.

use crate::common;

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use vyne_server::{Options, Recovery};

/// Waits until the directory holds this many copies.
#[track_caller]
fn copies(directory: &Path, count: usize) {
    let deadline = Instant::now() + LIMIT;
    loop {
        let found = fs::read_dir(directory).map_or(0, |entries| entries.count());
        if found == count {
            return;
        }
        assert!(Instant::now() < deadline, "{found} copies, not {count}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn files_are_saved_and_buffers_killed_with_their_recovery_copies() {
    let d = Directory::new();
    let (one, two) = (d.file("one", "1"), d.file("two", "2"));
    let kept = d.0.join("recovery");
    let server = common::isolated(Options {
        recovery: Some(Recovery {
            directory: kept.clone(),
            every: Duration::from_millis(20),
        }),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    let mut b = TestClient::new(&server);
    a.show(&one);
    a.run("a");
    a.show(&two);
    a.run("b");
    b.show(&two);
    copies(&kept, 2);

    // Killing, and losing the changes, removes the copy and not the file.
    a.run("C-x k RET y RET");
    a.until(|client| client.window().name == "one");
    b.hear("two was killed, so this window shows *scratch*");
    b.until(|client| client.window().name == "*scratch*");
    copies(&kept, 1);
    assert_eq!(fs::read_to_string(&two).unwrap(), "2");

    // Saving all, then saving as part of killing.
    b.run("C-x s ! RET");
    b.hear("Wrote ");
    assert_eq!(fs::read_to_string(&one).unwrap(), "a1");
    copies(&kept, 0);
    a.run("c");
    a.run("C-x k RET s a RET");
    a.hear("Wrote ");
    a.until(|client| client.window().name != "one");
    assert_eq!(fs::read_to_string(&one).unwrap(), "ac1");
    copies(&kept, 0);
    // Opened again, it is read afresh with nothing to recover.
    a.show(&one);
    assert_eq!(a.text(), "ac1");
    server.stop().unwrap();
}
