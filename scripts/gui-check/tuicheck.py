"""The terminal UI, driven for real: `vyne tui` runs in a pseudo-terminal of a given size, keys are typed
to it, and what it draws is read by a small terminal emulator (cursor moves, erasing, colours) into a
grid. The grid's text is compared with a text baseline, and the report shows it with its colours."""
import html
import os
import pty
import re
import select
import shutil
import struct
import subprocess
import time
import unicodedata
import fcntl
import termios
from pathlib import Path

PALETTE16 = ["#000", "#c33", "#3c3", "#cc3", "#58f", "#c3c", "#3cc", "#ccc",
             "#666", "#f66", "#6f6", "#ff6", "#8af", "#f6f", "#6ff", "#fff"]


def colour256(n):
    if n < 16:
        return PALETTE16[n]
    if n >= 232:
        v = 8 + (n - 232) * 10
        return f"rgb({v},{v},{v})"
    n -= 16
    levels = [0, 95, 135, 175, 215, 255]
    return f"rgb({levels[n // 36]},{levels[n // 6 % 6]},{levels[n % 6]})"


class Screen:
    """Just enough of a terminal to read what a full-screen program drew."""

    def __init__(self, rows, cols):
        self.rows, self.cols = rows, cols
        self.grid = [[(" ", None, None)] * cols for _ in range(rows)]
        self.r = self.c = 0
        self.fg = self.bg = None
        self.rev = False  # SGR 7: the cell is drawn with its colours swapped
        self.show = True  # whether the program shows the cursor, which html() marks
        self.buf = ""
        self.saved = (0, 0)

    def feed(self, text):
        self.buf += text
        i, buf = 0, self.buf
        while i < len(buf):
            ch = buf[i]
            if ch == "\x1b":
                m = re.compile(r"\x1b\[([0-9;:?<>=! ]*)([@-~])").match(buf, i)
                if m:
                    self.csi(m.group(1), m.group(2))
                    i = m.end()
                    continue
                m = re.compile(r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)").match(buf, i)
                if m:
                    i = m.end()
                    continue
                if i + 1 >= len(buf) or buf[i + 1] in "[]":
                    break  # an escape sequence still arriving
                if buf[i + 1] == "7":
                    self.saved = (self.r, self.c)
                elif buf[i + 1] == "8":
                    self.r, self.c = self.saved
                i += 2
                continue
            i += 1
            if ch == "\r":
                self.c = 0
            elif ch == "\n":
                self.r = min(self.r + 1, self.rows - 1)
            elif ch == "\b":
                self.c = max(self.c - 1, 0)
            elif ch >= " ":
                self.put(ch)
        self.buf = buf[i:]

    def put(self, ch):
        width = 0 if unicodedata.combining(ch) else 2 if unicodedata.east_asian_width(ch) in "WF" else 1
        if width == 0:
            return
        if self.c + width > self.cols:
            self.c, self.r = 0, min(self.r + 1, self.rows - 1)
        fg, bg = (self.bg or "rgb(15,17,21)", self.fg or "rgb(228,231,238)") if self.rev else (self.fg, self.bg)
        self.grid[self.r][self.c] = (ch, fg, bg)
        if width == 2 and self.c + 1 < self.cols:
            self.grid[self.r][self.c + 1] = ("", fg, bg)
        self.c += width

    def csi(self, args, final):
        nums = [int(x) if x.isdigit() else 0 for x in re.split(r"[;:]", args.lstrip("?<>=! "))] if args else []
        n = nums[0] if nums and nums[0] else 1
        if args == "?25" and final in "hl":
            self.show = final == "h"
        if args.startswith(("?", "<", ">", "=")) and final != "m":
            return
        if final in "Hf":
            self.r = min(max((nums[0] if nums and nums[0] else 1) - 1, 0), self.rows - 1)
            self.c = min(max((nums[1] if len(nums) > 1 and nums[1] else 1) - 1, 0), self.cols - 1)
        elif final == "A":
            self.r = max(self.r - n, 0)
        elif final == "B":
            self.r = min(self.r + n, self.rows - 1)
        elif final == "C":
            self.c = min(self.c + n, self.cols - 1)
        elif final == "D":
            self.c = max(self.c - n, 0)
        elif final == "G":
            self.c = min(n - 1, self.cols - 1)
        elif final == "d":
            self.r = min(n - 1, self.rows - 1)
        elif final == "J":
            mode = nums[0] if nums else 0
            blank = (" ", None, self.bg)
            if mode in (2, 3):
                self.grid = [[blank] * self.cols for _ in range(self.rows)]
            elif mode == 0:
                self.grid[self.r][self.c:] = [blank] * (self.cols - self.c)
                for r in range(self.r + 1, self.rows):
                    self.grid[r] = [blank] * self.cols
        elif final == "K":
            mode = nums[0] if nums else 0
            blank = (" ", None, self.bg)
            if mode == 0:
                self.grid[self.r][self.c:] = [blank] * (self.cols - self.c)
            elif mode == 1:
                self.grid[self.r][:self.c + 1] = [blank] * (self.c + 1)
            else:
                self.grid[self.r] = [blank] * self.cols
        elif final == "X":
            for k in range(self.c, min(self.c + n, self.cols)):
                self.grid[self.r][k] = (" ", None, self.bg)
        elif final == "m":
            self.sgr(nums or [0])

    def sgr(self, nums):
        i = 0
        while i < len(nums):
            n = nums[i]
            if n == 0:
                self.fg = self.bg = None
                self.rev = False
            elif n == 7:
                self.rev = True
            elif n == 27:
                self.rev = False
            elif 30 <= n <= 37:
                self.fg = PALETTE16[n - 30]
            elif 90 <= n <= 97:
                self.fg = PALETTE16[n - 82]
            elif 40 <= n <= 47:
                self.bg = PALETTE16[n - 40]
            elif 100 <= n <= 107:
                self.bg = PALETTE16[n - 92]
            elif n == 39:
                self.fg = None
            elif n == 49:
                self.bg = None
            elif n in (38, 48) and i + 1 < len(nums):
                if nums[i + 1] == 5 and i + 2 < len(nums):
                    colour = colour256(nums[i + 2])
                    i += 2
                elif nums[i + 1] == 2 and i + 4 < len(nums):
                    colour = f"rgb({nums[i + 2]},{nums[i + 3]},{nums[i + 4]})"
                    i += 4
                else:
                    colour = None
                if n == 38:
                    self.fg = colour
                else:
                    self.bg = colour
            i += 1

    def lines(self):
        return ["".join(c[0] or "" for c in row).rstrip() for row in self.grid]

    def html(self):
        out = []
        for y, row in enumerate(self.grid):
            cells, run = [], None
            for x, (ch, fg, bg) in enumerate(row):
                if ch == "":
                    continue
                if self.show and (y, x) == (self.r, self.c):
                    fg, bg = bg or "rgb(15,17,21)", fg or "rgb(228,231,238)"
                key = (fg, bg)
                if run and run[0] == key:
                    run[1].append(ch)
                else:
                    run = (key, [ch])
                    cells.append(run)
            out.append("".join(
                f"<span style='{'color:' + fg + ';' if fg else ''}{'background:' + bg + ';' if bg else ''}'>{html.escape(''.join(t))}</span>"
                for (fg, bg), t in cells))
        return "\n".join(out)


def key_bytes(token):
    """The bytes of a key in Emacs notation: C-x, M-x, RET, SPC, TAB, <up>, or a character."""
    named = {"RET": b"\r", "SPC": b" ", "TAB": b"\t", "DEL": b"\x7f", "ESC": b"\x1b", "<up>": b"\x1b[A",
             "<down>": b"\x1b[B", "<right>": b"\x1b[C", "<left>": b"\x1b[D"}
    if token in named:
        return named[token]
    if token.startswith("C-M-") and len(token) == 5:
        return b"\x1b" + bytes([ord(token[4]) & 0x1f])
    if token.startswith("C-") and len(token) == 3:
        return bytes([ord(token[2]) & 0x1f])
    if token.startswith("M-") and len(token) > 2:
        return b"\x1b" + key_bytes(token[2:])
    return token.encode()


def wait_token(token):
    m = re.fullmatch(r"wait:(\d+)", token)
    return int(m.group(1)) / 1000 if m else None


def run_tui(argv, env, cwd, size, tokens):
    rows, cols = size
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    env = dict(env, TERM="xterm-256color", COLORTERM="truecolor", COLUMNS=str(cols), LINES=str(rows),
               VYNE_CANVAS="braille")
    p = subprocess.Popen(argv, cwd=cwd, env=env, stdin=slave, stdout=slave, stderr=slave, close_fds=True,
                         start_new_session=True)
    os.close(slave)
    screen = Screen(rows, cols)
    import codecs
    decoder = codecs.getincrementaldecoder("utf-8")("replace")  # a character may arrive in two reads

    def pump(seconds):
        end = time.time() + seconds
        while time.time() < end:
            ready, _, _ = select.select([master], [], [], 0.05)
            if ready:
                try:
                    data = os.read(master, 65536)
                except OSError:
                    return
                screen.feed(decoder.decode(data))

    try:
        # The server starts and the first frame is drawn.
        end = time.time() + 15
        while time.time() < end and not any(screen.lines()):
            pump(0.2)
        pump(0.5)
        for token in tokens:
            pause = wait_token(token)
            if pause is not None:
                pump(pause)
                continue
            os.write(master, key_bytes(token))
            pump(0.6)
        pump(1.0)
    finally:
        try:
            os.killpg(p.pid, 15)
        except ProcessLookupError:
            pass
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, 9)
        os.close(master)
    return screen


def tokenise(text):
    """Keys of a TUI scenario are separated by spaces; `type(text)` types a text, and a space in it
    is SPC."""
    out = []
    for token in re.findall(r"type\(.*?\)|\S+", text):
        if token.startswith("type("):
            out += ["SPC" if c == " " else c for c in token[5:-1]]
        else:
            out.append(token)
    return out


def check(sc, bless, root, out, work, prepare):
    name = sc["name"]
    tag = f"{name}-tui"
    res = {"status": "fail", "tag": tag, "design": sc.get("design"), "about": sc.get("about", ""), "note": "",
           "screen": "", "html": ""}
    fx, env, base = prepare(sc, tag)
    size = tuple(int(x) for x in sc.get("size", "30x100").split("x"))
    argv = [str(root / "target" / "debug" / "vyne"), "tui", "--appearance", sc.get("appearance", "dark")]
    if fx.get("file"):
        argv.append(str(fx["file"]))
    try:
        screen = run_tui(argv, env, fx.get("cwd", base), size, tokenise(sc.get("keys", "")))
    finally:
        import fixtures
        fixtures.stop(fx)
        subprocess.run(["pkill", "-f", str(base / "s.sock")], capture_output=True)
    lines = screen.lines()
    res["screen"] = "\n".join(lines)
    res["html"] = screen.html()
    shots = out / "tui"
    shots.mkdir(exist_ok=True)
    (shots / f"{tag}.txt").write_text(res["screen"] + "\n")
    (shots / f"{tag}.html").write_text(
        "<!doctype html><meta charset=utf-8><body style='background:#101218;color:#ddd;margin:0'>"
        f"<pre style='font:14px/1.15 Menlo,monospace;margin:8px'>{res['html']}</pre>")
    if not any(lines):
        res["note"] = "the terminal drew nothing"
        return res
    baseline = root / "docs" / "checks" / "gui" / "baseline" / f"{tag}.txt"
    ignore = set()
    for a, b in sc.get("ignore_rows", []):
        ignore.update(range(a, b + 1))
    if bless:
        baseline.parent.mkdir(parents=True, exist_ok=True)
        baseline.write_text(res["screen"] + "\n")
    if not baseline.exists():
        res["note"] = "no text baseline (run with --bless after looking at the screen)"
        return res
    want = baseline.read_text().rstrip("\n").split("\n")
    differ = [n for n in range(max(len(want), len(lines)))
              if n not in ignore and (lines[n] if n < len(lines) else "") != (want[n] if n < len(want) else "")]
    res["status"] = "pass" if not differ else "fail"
    if differ:
        n = differ[0]
        res["note"] = (f"{len(differ)} rows differ; first is row {n}: drew {lines[n] if n < len(lines) else ''!r}, "
                       f"baseline {want[n] if n < len(want) else ''!r}")
    return res
