#!/usr/bin/env python3
"""Times the window's frames on a large file, scrolling by parts of a line, by pages and typing.

    scripts/gui-check/frame-times.py [--lines N] [--steps N]

Needs `cargo build -p vyne-cli --features capture` first (a debug build: say so with the numbers). It
opens a Rust file of N lines (default 50,000) in a captured window with VYNE_FRAME_TIMES set, sends
STEPS of each kind of input, and prints, for each, the median, 95th percentile and worst of the
microseconds a frame spent building its elements (render), shaping the rows (prepare) and painting
them (paint). Scratch directories are under /tmp; nothing of the user's is touched."""
import argparse
import os
import shutil
import statistics
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VYNE = ROOT / "target" / "debug" / "vyne"
WORK = Path("/tmp/vft")

CHUNK = """\
/// Counts the distinct lines of {n}.
pub fn count_{n}(lines: &[String]) -> usize {{
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for line in lines {{
        *seen.entry(line.as_str()).or_default() += {n};
    }}
    // a comment that is long enough to be a row of its own, with `code` and a "string" in it
    seen.len()
}}

"""

KINDS = {
    "scroll by parts of a line": "scroll:300,300:1.3",
    "page down (C-v)": "ctrl-v",
    "type": "x",
}


def run(kind, keys, lines, steps):
    base = WORK / "run"
    if base.exists():
        shutil.rmtree(base)
    for d in ("home", "tmp", "run", "config", "state", "data", "xdg"):
        (base / d).mkdir(parents=True)
    base.chmod(0o700)
    (base / "config" / "init.scm").write_text(";; frame times: nothing of the user's\n")
    path = base / "big.rs"
    path.write_text("".join(CHUNK.format(n=n) for n in range(lines // 10 + 1)))
    log = base / "frames.log"
    env = {"PATH": "/usr/bin:/bin", "HOME": str(base / "home"), "TMPDIR": str(base / "tmp"),
           "VYNE_SOCKET": str(base / "s.sock"), "VYNE_CONFIG_DIR": str(base / "config"),
           "VYNE_STATE_DIR": str(base / "state"), "VYNE_DATA_DIR": str(base / "data"),
           "XDG_RUNTIME_DIR": str(base / "run"), "XDG_CONFIG_HOME": str(base / "xdg"),
           "VYNE_NO_TRAY": "1", "VYNE_FRAME_TIMES": str(log)}
    # The keys after a wait are the ones measured: what comes first is the file opening.
    sent = "wait:4000 " + " ".join([keys] * steps)
    cmd = [str(VYNE), "--capture", str(base / "out.png"), "--keys", sent, str(path)]
    r = subprocess.run(cmd, cwd=base, env=env, capture_output=True, text=True, timeout=900)
    if r.returncode:
        raise SystemExit(r.stdout + r.stderr)
    frames = [tuple(map(int, line.split())) for line in log.read_text().splitlines()]
    return frames[-steps * 2:] if len(frames) > steps * 2 else frames


def pct(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * p))]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--lines", type=int, default=50_000)
    ap.add_argument("--steps", type=int, default=150)
    args = ap.parse_args()
    print(f"debug build, {args.lines} lines, {args.steps} steps of each; microseconds per frame")
    print(f"{'input':28} {'frames':>6} {'phase':8} {'p50':>8} {'p95':>8} {'max':>8}   rows")
    for kind, keys in KINDS.items():
        frames = run(kind, keys, args.lines, args.steps)
        for i, phase in enumerate(("render", "prepare", "paint")):
            col = [f[i] for f in frames]
            rows = statistics.median(f[3] for f in frames)
            print(f"{kind if i == 0 else '':28} {len(frames) if i == 0 else '':>6} {phase:8} "
                  f"{statistics.median(col):>8.0f} {pct(col, .95):>8} {max(col):>8}   {rows if i == 0 else ''}")


if __name__ == "__main__":
    main()
