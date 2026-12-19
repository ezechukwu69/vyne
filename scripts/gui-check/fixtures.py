"""Named set-ups for the scenarios: each makes the files, repositories and helper servers a scenario
needs under its own directory, and says what the window is opened on. Everything is scratch: the
user's own files, repositories and servers are never touched."""
import json
import os
import re
import shutil
import sqlite3
import subprocess
import time
from pathlib import Path

DATE = "2026-11-20T12:00:00+00:00"
GIT_ENV = {"GIT_AUTHOR_NAME": "Ada Lovelace", "GIT_AUTHOR_EMAIL": "ada@example.org",
           "GIT_COMMITTER_NAME": "Ada Lovelace", "GIT_COMMITTER_EMAIL": "ada@example.org",
           "GIT_AUTHOR_DATE": DATE, "GIT_COMMITTER_DATE": DATE}

MAIN_RS = """\
//! The vyne editor.

use std::collections::HashMap;
use vyne_core::Editor;

/// Where it starts.
fn main() {
    let editor = Editor::new();
    editor.open("PLAN.md", 42);
    // the server keeps running
    run(editor);
}

fn run(editor: Editor) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for line in editor.lines() {
        *seen.entry(line.to_string()).or_default() += 1;
    }
    println!("{} distinct lines", seen.len());
}
"""

LIB_RS = """\
pub struct Editor {
    lines: Vec<String>,
}

impl Editor {
    pub fn new() -> Self {
        Editor { lines: Vec::new() }
    }

    pub fn open(&mut self, _name: &str, _line: usize) {}

    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}
"""

PLAN_MD = "# Vyne project plan\n\nSource of requirements for\nthe editor and its packages.\n"


def run(cmd, cwd, env=None, **kw):
    e = dict(os.environ)
    e.update(GIT_ENV)
    e.update(env or {})
    return subprocess.run(cmd, cwd=cwd, env=e, capture_output=True, text=True, check=kw.pop("check", True), **kw)


def git(d, *args):
    return run(["git", *args], d)


def write(path, text):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    return path


def home(base):
    h = Path(base) / "home"
    h.mkdir(parents=True, exist_ok=True)
    (h / ".gitconfig").write_text(
        "[user]\n\tname = Ada Lovelace\n\temail = ada@example.org\n[init]\n\tdefaultBranch = main\n"
        "[commit]\n\tgpgsign = false\n[core]\n\teditor = true\n")


def repo(base, name="vyne"):
    """A repository of a Rust crate with one commit."""
    home(base)
    d = Path(base) / name
    d.mkdir(parents=True, exist_ok=True)
    git(d, "init", "-q")
    write(d / "Cargo.toml", '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2021"\n')
    write(d / "src" / "main.rs", MAIN_RS)
    write(d / "src" / "lib.rs", LIB_RS)
    write(d / "PLAN.md", PLAN_MD)
    write(d / ".gitignore", "target\n")
    git(d, "add", "-A")
    git(d, "commit", "-q", "-m", "First commit")
    return d


def project(base):
    d = repo(base)
    return {"file": d / "src" / "main.rs", "cwd": d}


def local_history(base):
    """A file saved four times before, with its copies kept at fixed times: the timeline lists them."""
    fx = project(base)
    lines = MAIN_RS.splitlines(keepends=True)
    cuts = [max(1, len(lines) * k // 5) for k in (2, 3, 4)] + [len(lines)]
    stamps = [1795176000000 + 3600000 * 5 * n for n in range(4)]
    init = ""
    for cut, stamp in zip(cuts, stamps):
        init += f"(local-history-record! {json.dumps(os.path.realpath(fx['file']))} {json.dumps(''.join(lines[:cut]))} 50 1048576 {stamp})\n"
    fx["init"] = init
    return fx


def status_hidden(base):
    fx = project(base)
    fx["init"] = "(set-setting! 'status-line #f)\n"
    return fx


def popup_words(base):
    fx = project(base)
    fx["init"] = '(define-component "words"\n  (lambda (state) (column (ui-list "w" \'label "Words" \'rows 6)))\n  #f (hash))\n(define-command \'pop \'user "Show words." "C-c 0"\n  (lambda (cx)\n    (ui-popup-beside! cx "words" "*words*" #f 2)\n    (ui-model-set! cx "*words*" "w"\n      (list (list "a" "" "editor" "▫") (list "b" "" "edits" "▫") (list "c" "" "editing" "ƒ")))\n    (ui-model-view! cx "*words*" "w" "b" (list))))\n(bind-key "C-c 0" "pop")\n'
    return fx


def ui_gallery(base):
    """A surface of the toolkit's public building blocks: chips, key caps, a card, buttons and a bar."""
    fx = project(base)
    fx["init"] = (
        '(define-component "gallery"\n'
        '  (lambda (state)\n'
        '    (column (list \'gap 1)\n'
        '      (text "UI toolkit" \'face \'ui-heading)\n'
        '      (row (list \'gap 1)\n'
        '        (ui-chip "success" \'tone \'success) (ui-chip "warning" \'tone \'warning)\n'
        '        (ui-chip "info" \'tone \'info) (ui-chip "error" \'tone \'error) (ui-chip "muted"))\n'
        '      (row (text "Keys ") (text (ui-keycaps "C-x C-f")) (ui-fill) (text (ui-keycaps "RET")))\n'
        '      (ui-card (list \'title "Card")\n'
        '        (text "A rounded card, padded.")\n'
        '        (ui-progress 60 \'label "Indexing" \'face \'ui-accent))\n'
        '      (row (list \'gap 2)\n'
        '        (ui-button "Save" \'variant \'primary) (ui-button "Delete" \'variant \'danger)\n'
        '        (ui-button "Later" \'variant \'ghost) (ui-button "Plain"))\n'
        '      (ui-row-button "Open a file" (list (list "Open a file" "ui-text")) (ui-keycaps "RET") \'key "open")))\n'
        '  #f (hash))\n'
        '(define-command \'gallery \'user "Show the toolkit gallery." "C-c 0"\n'
        '  (lambda (cx) (ui-open! cx "gallery" "*gallery*")))\n'
        '(bind-key "C-c 0" "gallery")\n'
    )
    return fx


def mixed_sizes(base):
    """A Markdown file of scaled headings, prose in a proportional family and monospace code."""
    d = base / "notes"
    d.mkdir(parents=True)
    path = d / "notes.md"
    write(path, "# A long heading with `inline code` that has to go on to a second row of the window\n\n"
          "Prose is set in a proportional family, so its rows hold more narrow letters than a count of "
          "cells would allow: illicit little filling, minimum of mmmmm wide ones too.\n\n"
          "## A second heading\n\n"
          "    let code = \"stays in the editor font\";\n")
    init = ('(set-setting! \'wrap #t)\n'
            '(set-setting! \'markdown-live #f)\n'
            '(set-face! \'syntax.title.markup.h1 \'bold \'scale "1.6" \'family "Helvetica")\n'
            '(define-face \'prose \'family "Times New Roman")\n'
            '(font-lock! "prose" (list "any") "^Prose.*$" \'prose)\n')
    return {"file": path, "cwd": d, "init": init}


def scrolled(base):
    """A Rust file of numbered lines, long enough to scroll, for the window moved by parts of a line."""
    d = base / "scrolled"
    d.mkdir(parents=True)
    path = d / "numbers.rs"
    write(path, "".join(f"fn number_{n:02}() -> u32 {{ {n} }} // line {n}\n" for n in range(1, 61)))
    return {"file": path, "cwd": d}


def markdown_live(base):
    """A Markdown note of every kind of block live rendering draws, wrapped, the cursor on its last line."""
    d = base / "notes"
    d.mkdir(parents=True)
    path = d / "note.md"
    write(d / "Other note.md", "# Other note\n\n## Part\n\nText.\n")
    write(path, "# Live Markdown\n\n"
          "Prose with **bold**, *italic*, ~~struck~~ and `code`, and a [link to Vyne](https://example.org/vyne) "
          "that runs on long enough to be wrapped onto a second row of the window.\n\n"
          "Notes link as [[Other note]], [[Other note|by an alias]], [[Other note#Part]] and [[Nowhere yet]].\n\n"
          "## Lists\n\n- one\n- two\n  - nested\n1. first\n2. second\n- [ ] to do\n- [x] done\n\n"
          "### A quote and code\n\n> Quoted text\n> on two lines\n\n"
          "```rust\nfn main() {}\n```\n\n"
          "#### A table\n\n| Name | **Size** | Kind |\n|:---|---:|:---:|\n| a | 1 | x |\n| longer | 22 | [[Other note]] |\n\n"
          "The cursor's line shows its **marks**.\n")
    init = f"(set-setting! 'wrap #t)\n(set-setting! 'notes-directory \"{d}\")\n"
    return {"file": path, "cwd": d, "init": init}


def notes_backlinks(base):
    """A folder of three linked notes, the middle one open."""
    d = base / "notes"
    d.mkdir(parents=True)
    write(d / "Alpha.md", "# Alpha\n\nThe start. It leads to [[Beta]] and then to [[Gamma]].\n")
    path = d / "Beta.md"
    write(path, "---\naliases: [Second]\n---\n# Beta\n\nBack to [[Alpha]], then on to [[Gamma]].\n\n"
          "## Details\n\nLinked from elsewhere too.\n")
    write(d / "Gamma.md", "# Gamma\n\nThe end. See [[Second]] and [[Alpha]] for how it began.\n")
    return {"file": path, "cwd": d, "init": f"(set-setting! 'notes-directory \"{d}\")\n"}


def agenda(base):
    """Notes and Org files with dated headings across a week, which VYNE_TODAY makes the week of Wed 2 Dec 2026."""
    d = base / "notes"
    d.mkdir(parents=True)
    write(d / "Work.md", "# Work\n\n## DONE Review search PR :work:vyne:\nSCHEDULED: <2026-11-30 Mon 09:00-10:00>\n\n"
          "## NEXT Draft terminal design :vyne:\nSCHEDULED: <2026-12-01 Tue>\n\n"
          "## TODO Write the design canvas :vyne:design:\nSCHEDULED: <2026-12-02 Wed>\n\n"
          "## TODO Package manager review :work:\nSCHEDULED: <2026-12-03 Thu>\n")
    org = base / "org"
    org.mkdir()
    write(org / "plan.org", "* NEXT Release 0.3 :vyne:\nDEADLINE: <2026-12-04 Fri>\n** TODO Notes\nList what changed in M17.\n"
          "** DONE Tag build\n* TODO Home :home:\n** TODO Taxes\n** TODO Garden\n** TODO Boiler\n")
    write(org / "home.org", "* TODO Send invoice :home:\nDEADLINE: <2026-12-02 Wed>\n")
    init = f"(set-setting! 'notes-directory \"{d}\")\n(set-setting! 'agenda-files \"{org}\")\n"
    return {"file": d / "Work.md", "cwd": d, "init": init, "env": {"VYNE_TODAY": "2026-12-02"}}


def spelling(base):
    """Plain text with three misspelled words, and a Rust file with a misspelling in a comment, a string and a name."""
    d = base / "notes"
    d.mkdir(parents=True)
    path = d / "notes.txt"
    write(path, "Notes on spelling in this editor.\n\nThe quik brown fox jumps over the lazy dog.\n"
          "A lien of ordinary lenth, such as cats running and edited files have.\n"
          "Words like speling_error, camelCaseWrd and HTTPX are left alone.\n")
    write(d / "code.rs", "// A comment with a mispelled word.\nfn wrng_name() {\n    let text = \"a strng with an erorr\";\n}\n")
    init = "(set-setting-for! (list 'mode 'rust-mode) 'spell-check #t)\n"
    return {"file": path, "cwd": d, "init": init}


def commit(d, msg, files=None, when=None):
    for name, text in (files or {}).items():
        write(Path(d) / name, text)
    git(d, "add", "-A")
    env = {}
    if when:
        env = {"GIT_AUTHOR_DATE": when, "GIT_COMMITTER_DATE": when}
    run(["git", "commit", "-q", "-m", msg], d, env)


def hist(d, n=6):
    """A few commits on a file, one every day, from two authors."""
    for i in range(n):
        who = {"GIT_AUTHOR_NAME": "Grace Hopper", "GIT_AUTHOR_EMAIL": "grace@example.org"} if i % 2 else {}
        when = f"2026-11-{10 + i}T12:00:00+00:00"
        write(Path(d) / "src" / "util.rs", "".join(f"pub fn step_{k}() -> u32 {{ {k * i} }}\n" for k in range(i + 2)))
        git(d, "add", "-A")
        run(["git", "commit", "-q", "-m", f"util: step {i}"], d,
            dict(who, GIT_AUTHOR_DATE=when, GIT_COMMITTER_DATE=when))


def with_origin(d, base):
    """A bare clone of the repository as its origin, with the branch tracking it."""
    bare = Path(base) / "origin.git"
    run(["git", "clone", "-q", "--bare", str(d), str(bare)], base)
    git(d, "remote", "add", "origin", str(bare))
    git(d, "fetch", "-q", "origin")
    git(d, "branch", "-q", "--set-upstream-to=origin/main", "main")
    return bare


def git_changes(base):
    d = repo(base)
    hist(d, 4)
    with_origin(d, base)
    git(d, "checkout", "-q", "-b", "m9-git-jj")
    git(d, "push", "-q", "-u", "origin", "m9-git-jj")
    commit(d, "feat: the vc package's status buffer (M9)", {"src/vcs.rs": "pub fn register() {\n    vc_root();\n    vc_git_status(status);\n}\n"})
    commit(d, "feat: file hunks", {"src/hunks.rs": "pub fn hunks() {}\n"})
    write(d / "src" / "vcs.rs", "pub fn register() {\n    vc_root();\n    vc_git_status(porcelain_v2);\n    vc_git_file_hunks(file_hunks);\n    // JJ comes in J1, through the same names.\n}\n")
    write(d / "src" / "hunks.rs", "pub fn hunks() {}\npub fn more() {}\npub fn most() {}\n")
    write(d / "src" / "staged.rs", "pub fn staged() {}\n")
    git(d, "add", "src/staged.rs")
    write(d / "src" / "new.rs", "pub fn brand_new() {}\n")
    return {"file": d / "src" / "vcs.rs", "cwd": d}


def git_log(base):
    d = repo(base)
    hist(d, 5)
    with_origin(d, base)
    git(d, "checkout", "-q", "-b", "feature/log")
    commit(d, "feat: log graph", {"src/graph.rs": "pub fn graph() {}\n"}, "2026-11-16T09:00:00+00:00")
    git(d, "checkout", "-q", "main")
    commit(d, "fix: off by one", {"src/util.rs": "pub fn step_0() -> u32 { 1 }\n"}, "2026-11-17T09:00:00+00:00")
    run(["git", "merge", "--no-ff", "-q", "-m", "Merge branch 'feature/log'", "feature/log"], d,
        {"GIT_AUTHOR_DATE": "2026-11-18T09:00:00+00:00", "GIT_COMMITTER_DATE": "2026-11-18T09:00:00+00:00"})
    git(d, "tag", "v0.1.0")
    return {"file": d / "src" / "main.rs", "cwd": d}


def git_conflict(base):
    d = repo(base)
    write(d / "src" / "conflict.rs", "fn pick() -> &'static str {\n    \"base\"\n}\n\nfn keep() {}\n")
    commit(d, "add conflict.rs")
    git(d, "checkout", "-q", "-b", "theirs")
    commit(d, "theirs: pick theirs", {"src/conflict.rs": "fn pick() -> &'static str {\n    \"theirs\"\n}\n\nfn keep() {}\n"})
    git(d, "checkout", "-q", "main")
    commit(d, "ours: pick ours", {"src/conflict.rs": "fn pick() -> &'static str {\n    \"ours\"\n}\n\nfn keep() {}\n"})
    run(["git", "merge", "theirs"], d, check=False)
    return {"file": d / "src" / "conflict.rs", "cwd": d}


def git_conflict_other(base):
    d = repo(base)
    write(d / "src" / "gone.rs", "fn gone() {}\n")
    write(d / "src" / "moved.rs", "fn moved() { 1 }\n")
    (d / "logo.bin").write_bytes(bytes(range(256)))
    commit(d, "more files")
    git(d, "checkout", "-q", "-b", "theirs")
    git(d, "rm", "-q", "src/gone.rs")
    git(d, "mv", "src/moved.rs", "src/renamed.rs")
    (d / "logo.bin").write_bytes(bytes(range(255, -1, -1)))
    commit(d, "theirs: delete, rename, change binary")
    git(d, "checkout", "-q", "main")
    commit(d, "ours: edit", {"src/gone.rs": "fn gone() { 2 }\n", "src/moved.rs": "fn moved() { 3 }\n"})
    (d / "logo.bin").write_bytes(bytes(range(0, 256, 2)) * 2)
    commit(d, "ours: binary")
    run(["git", "merge", "theirs"], d, check=False)
    return {"file": d / "src" / "main.rs", "cwd": d}


def git_stash(base):
    d = repo(base)
    hist(d, 3)
    write(d / "src" / "util.rs", "pub fn changed() {}\n")
    git(d, "stash", "push", "-q", "-m", "work in progress on util")
    write(d / "src" / "main.rs", MAIN_RS + "// second stash\n")
    git(d, "stash", "push", "-q", "-m", "second idea")
    return {"file": d / "src" / "main.rs", "cwd": d}


def git_blame(base):
    d = repo(base)
    hist(d, 6)
    return {"file": d / "src" / "util.rs", "cwd": d}


def git_history(base):
    """One file with seven versions, by two authors, for stepping through."""
    d = repo(base)
    lines = ["pub fn register(engine: &mut Engine) {\n", "}\n"]
    subjects = ["feat: register the first command", "feat: the status buffer", "fix: a leading space", "feat: file hunks",
                "refactor: group the names", "feat: stash names", "fix: the stash count"]
    for i, subject in enumerate(subjects):
        lines.insert(len(lines) - 1, f"    engine.register_fn(\"vc-step-{i}\", step_{i});\n")
        who = {"GIT_AUTHOR_NAME": "Sam Rivera", "GIT_AUTHOR_EMAIL": "sam@example.org"} if i % 2 else {}
        when = f"2026-11-{20 + i}T12:00:00+00:00"
        write(d / "src" / "vcs.rs", "".join(lines))
        git(d, "add", "-A")
        run(["git", "commit", "-q", "-m", subject], d, dict(who, GIT_AUTHOR_DATE=when, GIT_COMMITTER_DATE=when))
    return {"file": d / "src" / "vcs.rs", "cwd": d}


def git_rebase(base):
    d = repo(base)
    hist(d, 6)
    four = git(d, "rev-parse", "--short", "HEAD~4").stdout.strip()
    return {"file": d / "src" / "main.rs", "cwd": d, "subst": {"head4": four}}


def git_worktrees(base):
    d = repo(base)
    hist(d, 3)
    git(d, "worktree", "add", "-q", str(Path(base) / "vyne-review"), "-b", "review")
    git(d, "worktree", "add", "-q", str(Path(base) / "vyne-hotfix"), "-b", "hotfix")
    git(d, "branch", "feature/a")
    git(d, "branch", "feature/b")
    return {"file": d / "src" / "main.rs", "cwd": d}


def git_pushing(base):
    """A push the remote refuses: someone else's commit is there."""
    d = repo(base)
    hist(d, 3)
    bare = with_origin(d, base)
    other = Path(base) / "other"
    run(["git", "clone", "-q", str(bare), str(other)], base)
    commit(other, "someone else's commit", {"src/theirs.rs": "fn theirs() {}\n"})
    git(other, "push", "-q", "origin", "main")
    commit(d, "my commit", {"src/mine.rs": "fn mine() {}\n"})
    return {"file": d / "src" / "main.rs", "cwd": d}


FAKES = Path(__file__).resolve().parent / "fakes"


def lsp_init():
    import sys
    return (f'(define-language-server! "rust-analyzer" (list "{sys.executable}" "{FAKES / "fake_lsp.py"}")\n'
            '  (list (list "rust-mode" "rust")) (list "Cargo.toml"))\n')


def lsp(base):
    fx = project(base)
    fx["init"] = lsp_init()
    return fx


def status_colours(base):
    """Evil on, a language server, lines changed since the commit and a segment of the user's own."""
    fx = lsp(base)
    write(fx["file"], MAIN_RS.replace("    // the server keeps running\n", "").replace("42", "7") + "\nfn more() {}\n")
    # The classic style, whose segments these colours are of.
    fx["init"] += ("(set-setting! 'status-line-style 'classic)\n"
                   "(set-setting! 'evil #t)\n"
                   "(define-status-segment! \"lines\" 'right 5\n"
                   "  (lambda (cx) (list (list (number->string (line-count cx)) 'info) (list \" lines\"))))\n"
                   "(set-face! 'status-project 'foreground \"#c7a0ff\" 'italic)\n"
                   "(set-face! 'status-state-insert 'foreground \"#0f1115\" 'background \"#74b8ff\")\n")
    return fx


def debugging(base):
    import sys
    fx = lsp(base)
    fx["init"] += f'(define-debug-adapter! "lldb" (list "{sys.executable}" "{FAKES / "fake_dap.py"}") (list "rust-mode"))\n'
    return fx


def testing(base):
    """A fake test run that prints what cargo prints, with two failures in src/main.rs."""
    fx = project(base)
    cwd = fx["cwd"]
    write(cwd / "Fake.toml", "")
    write(cwd / "fake.sh",
          "echo 'running 5 tests'\n"
          "echo 'test parser::tests::reads_numbers ... ok'\n"
          "echo 'test parser::tests::reads_strings ... ok'\n"
          "echo 'test parser::tests::rejects_empty ... FAILED'\n"
          "echo 'test eval::tests::adds ... ok'\n"
          "echo 'test eval::tests::divides_by_zero ... FAILED'\n"
          "echo; echo 'failures:'; echo\n"
          "echo '---- parser::tests::rejects_empty stdout ----'\n"
          "echo \"thread 'parser::tests::rejects_empty' panicked at src/main.rs:2:5:\"\n"
          "echo 'assertion `left == right` failed'; echo '  left: Ok(())'; echo ' right: Err(Empty)'; echo\n"
          "echo '---- eval::tests::divides_by_zero stdout ----'\n"
          "echo \"thread 'eval::tests::divides_by_zero' panicked at src/main.rs:4:9:\"\n"
          "echo 'attempt to divide by zero'; echo\n"
          "echo 'failures:'; echo '    eval::tests::divides_by_zero'; echo '    parser::tests::rejects_empty'; echo\n"
          "echo 'test result: FAILED. 3 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s'\n"
          "exit 101\n")
    fx["init"] = fx.get("init", "") + (
        "(define-test-runner! \"fake\" 'markers (list \"Fake.toml\")\n"
        "  'project (lambda (root) \"sh fake.sh\")\n  'parse %test-cargo-parse)\n")
    return fx


def png(path, w=64, h=32):
    """A small gradient picture, written with the standard library."""
    import struct
    import zlib
    rows = b"".join(b"\x00" + b"".join(bytes((x * 4 % 256, y * 8 % 256, 160)) for x in range(w)) for y in range(h))
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))
    Path(path).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                           + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def links(base):
    fx = project(base)
    path = fx["cwd"] / "links.txt"
    write(path, "The cursor starts on this line.\n\nRead https://example.com/guide first.\n")
    fx["file"] = path
    return fx


def pictures(base):
    fx = project(base)
    png(fx["cwd"] / "pic.png")
    fx["file"] = fx["cwd"] / "pic.png"
    return fx


def terminal(base):
    fx = project(base)
    fx["env"] = {"SHELL": "/bin/sh", "PS1": "$ ", "TERM": "xterm-256color"}
    return fx


def agent_terminal(name):
    """A real coding-agent CLI in a terminal, started on a fresh HOME so it shows its logged-out first screen."""
    def make(base):
        fx = terminal(base)
        real = shutil.which(name)
        if real is None:
            raise SystemExit(f"{name} is not installed here: this scenario needs the real program")
        (base / "bin" / name).symlink_to(real)
        return fx
    return make


def packages_updates(base):
    """Installed packages from file:// repositories: one with a newer commit, one whose newer commit wants another API."""
    fx = project(base)
    lock = "# Vyne's packages, written by Vyne.\n"
    for name, newer in (("notes-sync", "api 1"), ("rust-extras", "api 2")):
        d = Path(base) / "pkgs" / name
        d.mkdir(parents=True)
        git(d, "init", "-q")
        write(d / "vyne-package", f"name {name}\napi 1\nload {name}.scm\n")
        write(d / f"{name}.scm", "")
        git(d, "add", "-A")
        git(d, "commit", "-q", "-m", "first")
        first = git(d, "rev-parse", "HEAD").stdout.strip()
        checkout = Path(base) / "data" / "packages" / name / first
        checkout.mkdir(parents=True)
        run(f"git archive {first} | tar -x -C {checkout}", d, shell=True)
        if newer:
            write(d / "vyne-package", f"name {name}\n{newer}\nload {name}.scm\n")
            write(d / f"{name}.scm", "; second\n")
            git(d, "add", "-A")
            git(d, "commit", "-q", "-m", "second")
        lock += f"{name} on {first} file://{d} -\n"
    write(Path(base) / "config" / "packages.lock", lock)
    return fx


def agent_picker(base):
    """The picker with one terminal agent installed (a link named claude on the PATH, never run)."""
    fx = agent(["plan"])(base)
    (base / "bin" / "claude").symlink_to("/usr/bin/true")
    return fx


def agent_picker_remote(base):
    """The picker set to start an agent on another machine: two hosts in ~/.ssh/config (never
    connected to), and a command that fills the host, user and folder as typing them would."""
    fx = agent_picker(base)
    write(base / "home" / ".ssh" / "config", "Host devbox\n  HostName devbox.example\nHost staging\n")
    fx["init"] += (
        '(define-command "gc-remote" "agents" "Fill the picker for a host." "M-x g c - r e m o t e RET"\n'
        '  (lambda (cx) (ui-update! cx "*agent-start*" (lambda (s)\n'
        "    (%agent-remote-ready (hash-insert (hash-insert (hash-insert (hash-insert s 'host \"ssh:devbox\") 'user \"ada\") 'folder \"~/work/demo\") 'carry #t))))))\n"
    )
    return fx


def remote_hosts(base):
    """Hosts kept for remote:NAME (never connected to): one over ssh with a key file, one over
    tailscale ssh, and the key file remembered for a quick ssh:."""
    fx = project(base)
    keys = base / "home" / ".ssh"
    for key in ("work_ed25519", "deploy"):
        write(keys / key, "not a key: the panel only checks that a file is there\n")
    write(base / "state" / "remote-hosts.json", json.dumps([
        {"name": "work", "method": "ssh", "host": "192.0.2.10", "user": "root", "port": 2222,
         "identity": str(keys / "work_ed25519")},
        {"name": "box", "method": "tailscale", "host": "box", "user": "ada"},
        {"method": "ssh", "host": "192.0.2.20", "user": "deploy", "identity": str(keys / "deploy")},
    ], indent=2))
    return fx


def project_known(base):
    """The project, known to C-x p p."""
    fx = project(base)
    fx["init"] = f'(add-project! "{fx["cwd"]}")\n'
    return fx


def agent_picker_browse(base):
    """The picker docked, and the project's folder asked in the minibuffer, as its p row
    asks it, on a home of a few folders."""
    fx = agent_picker(base)
    for name in ["code", "notes", "work/demo", "work/site", ".cache"]:
        (base / "home" / name).mkdir(parents=True, exist_ok=True)
    fx["init"] += (
        '(define-command "gc-browse" "agents" "Ask for the project." "M-x g c - b r o w s e RET"\n'
        f'  (lambda (cx) (prompt-file! cx "Project: " "agent-project-chosen" "{base / "home"}/")))\n'
    )
    return fx


def agent(prompts):
    """The fake ACP agent started at launch, once for each prompt, in the project."""
    def make(base):
        fx = project(base)
        real = Path(__file__).resolve().parents[2] / "target" / "debug" / "fake-acp-agent"
        # A link in the scenario's own directory, so the path the picker shows is the same from any checkout.
        program = base / "bin" / "fake-acp-agent"
        program.parent.mkdir(parents=True, exist_ok=True)
        program.symlink_to(real)
        write(fx["cwd"] / "w.txt", "a\nb\nc\nd\ne\n")
        init = f'(acp-define-agent! "fake" "{program}" (list "1") #t)\n'
        for n, prompt in enumerate(prompts):
            prompt = prompt.replace("{w}", str(fx["cwd"] / "w.txt")).replace("{f}", str(fx["file"]))
            init += f'(define sid{n} (acp-start! "fake" "{fx["cwd"]}"))\n(acp-prompt! sid{n} "{prompt}" (list))\n'
        fx["init"] = init
        return fx
    return make


def forge(token=True, branch="feature", mode=""):
    """A repository on `feature` whose origin is a GitHub, which is a small server of this machine."""
    def make(base):
        import sys
        d = repo(base)
        git(d, "checkout", "-q", "-b", branch)
        git(d, "remote", "add", "origin", "git@github.com:acme/widgets.git")
        git(d, "config", f"branch.{branch}.remote", "origin")
        git(d, "config", f"branch.{branch}.merge", f"refs/heads/{branch}")
        p = subprocess.Popen([sys.executable, str(FAKES / "fake_forge.py"), mode], stdout=subprocess.PIPE, text=True)
        port = p.stdout.readline().strip()
        # The vc package is loaded after the init file and sets vc-forge-base itself, so a command
        # of the init file points it at the fake forge when the scenario's keys run it.
        body = f'(set! vc-forge-base "http://127.0.0.1:{port}")'
        if token:
            body += ' (%forge-test-token! "gui-check-token")'
        init = ('(define-command "gui-check-forge" "user" "Point the forge at the fake one." '
                f'"M-x g u i - c h e c k - f o r g e RET" (lambda (cx) {body}))\n')
        return {"file": d / "src" / "lib.rs", "cwd": d, "init": init, "procs": [p]}
    return make


def http_client(base):
    """A file of requests, an environment beside it that holds the server's address and a token, and
    a web server of this machine that answers canned JSON."""
    import sys
    d = repo(base)
    p = subprocess.Popen([sys.executable, str(FAKES / "fake_http.py")], stdout=subprocess.PIPE, text=True)
    port = p.stdout.readline().strip()
    write(d / "api.http", "@page = 1\n\n### list users\n# @name users\nGET {{host}}/users?page={{page}}\nAccept: application/json\nAuthorization: Bearer {{token}}\n\n###\nPOST {{host}}/users\nContent-Type: application/json\n\n{\"name\": \"Ada\"}\n")
    write(d / "http-client.env.json", json.dumps({"$shared": {"host": f"http://127.0.0.1:{port}"}, "dev": {"token": "dev-token-8f3a1c"}}))
    return {"file": d / "api.http", "cwd": d, "procs": [p]}


def forge_agent(base):
    """The forge, and the fake ACP agent that drafts a review of it."""
    fx = forge()(base)
    program = Path(__file__).resolve().parents[2] / "target" / "debug" / "fake-acp-agent"
    fx["init"] += f'(acp-define-agent! "fake" "{program}" (list "1") #t)\n'
    fx["init"] += '(define-command "gui-check-agent" "user" "Name the agent that reviews." "M-x g u i - c h e c k - a g e n t RET" (lambda (cx) (set! vc-review-agent-name "fake")))\n'
    return fx


def jj_env(base):
    """Everything jj would make random or take from the clock, fixed."""
    return {"JJ_USER": "Ada Lovelace", "JJ_EMAIL": "ada@example.org", "JJ_TIMESTAMP": "2026-11-20T12:00:00+00:00",
            "JJ_OP_TIMESTAMP": "2026-11-20T12:00:00+00:00", "JJ_RANDOMNESS_SEED": "1", "JJ_OP_HOSTNAME": "host",
            "JJ_OP_USERNAME": "ada", "JJ_CONFIG": str(Path(base) / "jj-config.toml")}


def jj(d, *args, **kw):
    # A seed of its own for each command, or every change would have the same id.
    # Counted for each repository, so that a scenario's ids do not depend on the runs before it.
    counts = jj.__dict__.setdefault("counts", {})
    counts[str(d)] = counts.get(str(d), 0) + 1
    return run(["jj", *args], d, dict(jj_env(Path(d).parent), JJ_RANDOMNESS_SEED=str(counts[str(d)])), **kw)


def jj_repo(base):
    home(base)
    d = Path(base) / "vyne"
    d.mkdir(parents=True)
    write(Path(base) / "jj-config.toml", '[ui]\ndefault-command = "log"\npaginate = "never"\n')
    jj(d, "git", "init", "--colocate")
    write(d / "Cargo.toml", '[package]\nname = "demo"\nversion = "0.1.0"\n')
    write(d / "src" / "main.rs", MAIN_RS)
    jj(d, "describe", "-m", "feat: first change")
    jj(d, "new", "-m", "feat: second change")
    write(d / "src" / "lib.rs", LIB_RS)
    jj(d, "bookmark", "create", "main", "-r", "@-")
    jj(d, "new", "-m", "wip: working copy")
    write(d / "src" / "main.rs", MAIN_RS + "// edited\n")
    write(d / "notes.txt", "a new file\n")
    return {"file": d / "src" / "main.rs", "cwd": d,
            "env": jj_env(base)}


def nofile(base):
    """No file to open, and projects opened before: one with a name that takes all its row."""
    fx = project(base)
    fx["file"] = None
    # Deep enough that the end of each path, which is what is shown, is the same on every run.
    home = base / "home-of-whoever-works-here" / "development" / "rust"
    for name in ("laravel-rust-core-0.1.4", "dotfiles", "vyne"):
        (home / name).mkdir(parents=True)
        fx["init"] = fx.get("init", "") + f'(remember-project! "{home / name}")\n'
    return fx


def session_kept(base):
    """No file to open, and a session the last run left: two workspaces, the first with two windows side by side."""
    fx = nofile(base)
    d = Path(fx["cwd"]).resolve()  # the paths Vyne opens are the real ones, not /tmp's link
    window = lambda n: {"window": n}
    pane = lambda name, line, column, tabs: {"file": str(d / name), "line": line, "column": column, "top": 0,
                                           "tabs": [str(d / t) for t in tabs]}
    kept = {"version": 1, "workspaces": [
        {"name": "vyne", "directory": str(d), "current": True,
         "files": [str(d / "src" / "main.rs"), str(d / "src" / "lib.rs")],
         "windows": {"layout": {"split": {"right": True, "share": 50, "spawned": 50, "fine": [5000, 5000],
                                          "first": window(0), "second": window(1)}},
                     "panes": [pane("src/main.rs", 6, 4, ["src/main.rs"]), pane("src/lib.rs", 9, 8, ["src/lib.rs"])],
                     "focused": 0}},
        {"name": "notes", "directory": None, "current": False, "files": [str(d / "PLAN.md")],
         "windows": {"layout": window(0), "panes": [pane("PLAN.md", 2, 0, ["PLAN.md"])], "focused": 0}}]}
    out = base / "state" / "workspaces"
    out.mkdir(parents=True, exist_ok=True)
    out.chmod(0o700)  # Vyne believes a file only if nobody but the user could have written it
    (out / "workspaces.json").write_text(json.dumps(kept))
    return fx


def themed(base):
    """The project with a built-in theme that is not Vyne's own, one for each appearance."""
    fx = project(base)
    fx["init"] = "(set-setting! 'theme-dark 'catppuccin-mocha)\n(set-setting! 'theme-light 'solarized-light)\n"
    return fx


def long_lines(wrap):
    """A file whose second line is far wider than the window, with the marks of blanks and indentation on."""
    def make(base):
        d = base / "long"
        d.mkdir(parents=True)
        path = d / "long.rs"
        items = ", ".join(f"\"item {n}\"" for n in range(1, 41))
        write(path, f"fn items() -> Vec<&'static str> {{\n    let all = vec![{items}];\n"
              "    if all.is_empty() {\n        for item in &all {\n            println!(\"{item}\");\n        }\n    }\n"
              "    all\n}\n")
        init = ("(set-setting! 'wrap #t)\n(set-setting! 'line-numbers 'relative)\n"
                "(set-setting! 'show-whitespace #t)\n(set-setting! 'indent-guides 4)\n" if wrap else "")
        return {"file": path, "cwd": d, "init": init}
    return make


def wrap_indent(base):
    """Indented text, list items and a comment, each longer than the window, with wrapping on."""
    d = base / "wrapindent"
    d.mkdir(parents=True)
    path = d / "notes.txt"
    words = "the rows after the first start where the text of the line does, under its indentation, not at the edge "
    write(path, "Notes on wrapping\n"
          f"    An indented paragraph: {words * 2}\n"
          f"- A list item: {words * 2}\n"
          f"  - A nested item: {words}\n"
          f"12. A numbered item: {words * 2}\n"
          f"// A comment: {words * 2}\n"
          f"A plain line has nothing to keep: {words * 2}\n")
    init = "(set-setting! 'wrap #t)\n(set-setting! 'comment-string \"// %s\")\n(set-setting! 'spell-check #f)\n"
    return {"file": path, "cwd": d, "init": init}


def folds(base):
    """A file without a grammar whose lines are indented under others, with the fold markers on."""
    d = base / "folds"
    d.mkdir(parents=True)
    path = d / "config.txt"
    write(path, "server:\n  host: example.org\n  ports:\n    - 80\n    - 443\n  tls:\n    cert: a.pem\n"
          "    key: a.key\ndatabase:\n  url: postgres://db\n  pool: 8\nlogging:\n  level: info\n  file: out.log\n")
    return {"file": path, "cwd": d, "init": "(set-setting! 'fold-markers #t)\n(set-setting! 'spell-check #f)\n"}


def folds_evil(base):
    """The same with Evil's keys."""
    fx = folds(base)
    fx["init"] += "(set-setting! 'evil #t)\n"
    return fx


def names(base):
    """A file that uses one name in several places, and columns that line up."""
    d = base / "names"
    d.mkdir(parents=True)
    path = d / "order.rs"
    write(path, "fn order() {\n    let count = first();\n    let total = count * 2;\n"
          "    show(count, total);\n}\n\nfn table() {\n    let red   = 1;\n    let green = 2;\n"
          "    let blue  = 3;\n}\n")
    return {"file": path, "cwd": d}


def board_store(base):
    """A project and the board's store for it, its tables made by the store's own migrations,
    read from board-store's source: the fixture, the project's root and the open database."""
    fx = project(base)
    root = str(fx["cwd"])
    state = Path(base) / "state"
    (state / "board").mkdir(parents=True, exist_ok=True)
    write(state / "projects", root + "\n")
    src = (Path(__file__).resolve().parents[2] / "crates/board-store/src/lib.rs").read_text()
    body = src[src.index("pub const MIGRATIONS: &[&str] = &["):]
    migrations = re.findall(r'"((?:[^"\\]|\\.)*)"', body[:body.index("\n];")])
    db = sqlite3.connect(state / "board" / "board.db")
    for sql in migrations:
        db.executescript(sql)
    db.execute(f"PRAGMA user_version = {len(migrations)}")
    return fx, root, db


def board_proposed(base):
    """A goal whose master has proposed a plan of four items, not yet approved."""
    fx, root, db = board_store(base)
    goal = {"slug": "loan-origination", "title": "Loan origination", "description": "", "criteria": [],
            "tags": [], "agent": None, "model": None, "host": None}
    items = [
        {"title": "Application schema", "detail": "Tables for applicants and loans.", "files": ["db/schema.sql"], "agent": "claude-code"},
        {"title": "Credit check", "files": ["src/credit.rs"], "agent": "codex"},
        {"title": "Application form", "files": ["src/form.rs"], "after": [0]},
        {"title": "Underwriting rules", "files": ["src/rules.rs"], "after": [1, 2], "agent": "claude-code"},
    ]
    plan = {"title": "Loan origination", "description": "", "criteria": [], "tags": [], "items": items}
    now = int(time.time() * 1000)
    db.execute("INSERT INTO deliverables (project, slug, data, created_ms, updated_ms) VALUES (?, ?, ?, ?, ?)",
               (root, goal["slug"], json.dumps(goal), now, now))
    db.execute("INSERT INTO cards (id, project, status, title, detail, files, attempt, created_ms, updated_ms,"
               " deliverable, position, node_status, kind, handoff) VALUES"
               " (1, ?, 'completed', 'Plan', '', '[]', 0, ?, ?, ?, 1, 'needs_review', 'plan', ?)",
               (root, now, now, goal["slug"], json.dumps(plan)))
    # Two minutes back, so the timeline's age reads the same however long the capture takes.
    db.execute("INSERT INTO events (at_ms, kind, card, data) VALUES (?, 'plan.submitted', 1, ?)",
               (now - 120_000, json.dumps({"goal": goal["slug"], "nodes": len(items), "title": plan["title"]})))
    db.commit()
    db.close()
    return fx


def board_approved(base):
    """A goal whose plan was approved and is under way: nodes done, running, to review,
    blocked, ready and pending, over four layers, as the design's graph has them."""
    fx, root, db = board_store(base)
    goal = {"slug": "session-restore", "title": "Session restore", "description": "", "criteria": [],
            "tags": [], "agent": None, "model": None, "host": None}
    now = int(time.time() * 1000)
    db.execute("INSERT INTO deliverables (project, slug, data, created_ms, updated_ms) VALUES (?, ?, ?, ?, ?)",
               (root, goal["slug"], json.dumps(goal), now, now))
    # id, title, card status, node status, kind, needs.
    nodes = [
        (1, "Plan", "completed", "done", "plan", []),
        (2, "Snapshot format", "completed", "done", "work", []),
        (3, "Save on quit", "completed", "done", "work", [2]),
        (4, "Serializer", "claimed", "running", "work", [2]),
        (5, "Restore terminals", "queued", "open", "work", [2]),
        (6, "Restore on start", "completed", "needs_review", "work", [3]),
        (7, "Scheme API", "queued", "open", "work", [4]),
        (8, "Window layout", "needs_you", "blocked", "work", [3]),
        (9, "Docs page", "queued", "open", "work", [6]),
        (10, "Check: round trip", "queued", "open", "check", [6, 7]),
        (11, "Migrate old sessions", "queued", "open", "work", [8]),
    ]
    for at, (id, title, status, node, kind, needs) in enumerate(nodes):
        db.execute("INSERT INTO cards (id, project, status, title, detail, files, attempt, created_ms, updated_ms,"
                   " deliverable, position, node_status, kind) VALUES (?, ?, ?, ?, '', '[]', 1, ?, ?, ?, ?, ?, ?)",
                   (id, root, status, title, now, now, goal["slug"], at + 1, node, kind))
        for need in needs:
            db.execute("INSERT INTO card_needs (card, needs) VALUES (?, ?)", (id, need))
    db.execute("INSERT INTO events (at_ms, kind, card, data) VALUES (?, 'plan.approved', 1, ?)",
               (now - 120_000, json.dumps({"goal": goal["slug"]})))
    db.commit()
    db.close()
    return fx


def board_long(base):
    """A goal with more than fits: a long name, a chain of eight layers with a fork, titles and
    agents too long for a card, three workers and a master running (on a remote host, so that
    the engine waits on them rather than calling them lost), and forty events in its timeline."""
    fx, root, db = board_store(base)
    slug = "loan-origination-issue-in-the-approval-flow"
    goal = {"slug": slug, "title": "Loan origination issue in the approval flow", "description": "", "criteria": [],
            "tags": [], "agent": None, "model": None, "host": None}
    now = int(time.time() * 1000)
    db.execute("INSERT INTO deliverables (project, slug, data, created_ms, updated_ms) VALUES (?, ?, ?, ?, ?)",
               (root, slug, json.dumps(goal), now, now))
    nodes = [
        (1, "Plan", "completed", "done", "plan", []),
        (2, "Reproduce and locate the origination defect in loans.service.js", "completed", "done", "work", []),
        (3, "Fix root cause in the loan creation store and its approval step", "claimed", "running", "work", [2]),
        (4, "Backfill or data repair for loans created while the defect was live", "claimed", "running", "work", [2]),
        (5, "Audit the approval flow's other callers for the same mistake", "claimed", "running", "work", [2]),
        (6, "Run tests and regression checks across origination and approval", "queued", "open", "check", [3, 4]),
        (7, "Write the migration note for support and the release notes", "queued", "open", "work", [6]),
        (8, "Review the change with the payments team before it ships", "queued", "open", "work", [7]),
        (9, "Ship behind a flag to one region and watch the error rate", "queued", "open", "work", [8]),
        (10, "Turn the flag on everywhere and remove the old code path", "queued", "open", "work", [9]),
    ]
    for at, (id, title, status, node, kind, needs) in enumerate(nodes):
        detail = ("Read the loan creation and origination path (loans.service.js, useLoanCreationStore, the loan"
                  " application and approval flow). Work out what goes wrong, with a failing test or a concrete"
                  " reproduction, and name the line where the amount is lost.") if id == 2 else ""
        db.execute("INSERT INTO cards (id, project, status, title, detail, files, attempt, created_ms, updated_ms,"
                   " deliverable, position, node_status, kind) VALUES (?, ?, ?, ?, ?, '[]', 1, ?, ?, ?, ?, ?, ?)",
                   (id, root, status, title, detail, now, now, slug, at + 1, node, kind))
        for need in needs:
            db.execute("INSERT INTO card_needs (card, needs) VALUES (?, ?)", (id, need))
    # No runs: the engine marks one it cannot reach lost when it starts, and its age would
    # change from one capture to the next.
    kinds = ["node.added", "run.starting", "run.running", "node.overlap", "new_work"]
    for n in range(40):
        db.execute("INSERT INTO events (at_ms, kind, card, data) VALUES (?, ?, ?, ?)",
                   (now - 120_000 - n * 60_000, kinds[n % len(kinds)], 2 + n % 9, json.dumps({"goal": slug})))
    db.execute("INSERT INTO events (at_ms, kind, card, data) VALUES (?, 'plan.approved', 1, ?)",
               (now - 3_000_000, json.dumps({"goal": slug})))
    db.commit()
    db.close()
    return fx


def board_long_decision(base):
    """The goal under way, with a decision of the master hundreds of characters long."""
    fx = board_approved(base)
    db = sqlite3.connect(Path(base) / "state" / "board" / "board.db")
    reason = ("Node 2 is running, so it can't be removed. Its worker reports the snapshot format is settled and "
              "the serializer depends on it; removing it now would orphan node 4 and lose an hour of work, so the "
              "graph keeps it and adds a check after node 6 instead, which covers the round trip the user asked for.")
    db.execute("INSERT INTO events (at_ms, kind, card, data) VALUES (?, 'decision', 4, ?)",
               (int(time.time() * 1000) - 300_000, json.dumps({"tool": "revise_graph", "reason": reason})))
    db.commit()
    db.close()
    return fx


def board_chat(base):
    """The goal under way with a master that has spoken: its run, ended so that no engine looks for
    its host, its transcript in the scratch home, two messages of the user and major actions."""
    fx = board_approved(base)
    root, home = str(fx["cwd"]), Path(base) / "home"
    db = sqlite3.connect(Path(base) / "state" / "board" / "board.db")
    now = int(time.time() * 1000)
    at = lambda minutes: now - minutes * 60_000
    session = "5e55104e-0000-4000-8000-000000000001"
    path = home / ".claude" / "projects" / "project" / f"{session}.jsonl"
    db.execute("INSERT INTO agent_runs (id, node, role, agent, model, dir, worktree, state, resume, transcript, started_ms, ended_ms)"
               " VALUES (1, 1, 'master', 'claude-code', 'opus', ?, ?, 'exited', ?, ?, ?, ?)",
               (str(Path(base) / "state" / "gone"), root, session, str(path), at(90), at(1)))
    for body, minutes, read in [("Keep the old session file until the new one is proven.", 40, 39), ("Is the window layout worth a check node?", 3, None)]:
        db.execute("INSERT INTO messages (project, task, to_run, body, at_ms, delivered_ms) VALUES (?, 'session-restore', 1, ?, ?, ?)",
                   (root, body, at(minutes), at(read) if read else None))
    # Held, so that the engine starts no worker while the picture is taken.
    db.execute("UPDATE deliverables SET held_ms = ?", (at(2),))
    goal = {"goal": "session-restore"}
    db.execute("DELETE FROM events")
    for minutes, kind, card, data in [
        (80, "plan.submitted", 1, {"nodes": 10, "title": "Session restore"}),
        (75, "plan.approved", 1, {"nodes": list(range(2, 12))}),
        (60, "node.merged", 2, {}),
        (39, "decision", 8, {"tool": "answer_worker", "answer": "Keep both files and read the new one first.", "reason": "The user asked for it."}),
        (30, "decision", 3, {"tool": "accept_node", "reason": "The save runs on quit and its test passes on both platforms."}),
        (29, "node.merged", 3, {}),
        (8, "conflict", 8, {"files": ["src/layout.rs", "src/window.rs"]}),
    ]:
        db.execute("INSERT INTO events (at_ms, kind, card, data) VALUES (?, ?, ?, ?)", (at(minutes), kind, card, json.dumps({**goal, **data})))
    db.commit()
    db.close()
    lines = []
    for minutes, text in [
        (79, "The plan has ten nodes over four layers. The snapshot format comes first, as everything else reads it."),
        (38.5, "Agreed: the old file stays, and the new one is read first.\n\n- Restore on start falls back to the old file\n- Migrate old sessions removes it, as the last node"),
        (7, "Window layout conflicts with what Save on quit merged. Both change how a split is stored, so I will send its "
            "worker back with the merged branch rather than resolve it here."),
    ]:
        stamp = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime(at(minutes) / 1000))
        lines.append(json.dumps({"type": "assistant", "sessionId": session, "cwd": root, "timestamp": stamp,
                                 "message": {"content": [{"type": "text", "text": text}]}}))
    write(path, "\n".join(lines) + "\n")
    return fx


def board_worktrees(base):
    """The goal under way, and the worktrees its done nodes left: one clean, one of a title too
    long for its column with changes not committed, and one with a commit not merged."""
    fx = board_approved(base)
    root = Path(fx["cwd"])
    db = sqlite3.connect(Path(base) / "state" / "board" / "board.db")
    db.execute("UPDATE cards SET title = 'Save on quit, and when the window closes, and every few minutes between' WHERE id = 3")
    db.execute("UPDATE cards SET node_status = 'removed' WHERE id = 11")
    db.commit()
    db.close()
    git(root, "branch", "task/session-restore")
    for node in (2, 3, 11):
        tree = root / ".vyne/worktrees/session-restore.nodes" / str(node)
        git(root, "worktree", "add", "-q", "-b", f"task/session-restore-node-{node}", str(tree), "task/session-restore")
    trees = root / ".vyne/worktrees/session-restore.nodes"
    write(trees / "3" / "draft.txt", "draft\n")
    write(trees / "11" / "notes.txt", "notes\n")
    git(trees / "11", "add", "-A")
    git(trees / "11", "commit", "-q", "-m", "Notes")
    return fx


FIXTURES = {"wrap-indent": wrap_indent, "folds": folds, "folds-evil": folds_evil, "names": names, "themed": themed, "long-line": long_lines(False), "long-line-wrapped": long_lines(True),
            "scrolled": scrolled, "spelling": spelling, "popup-words": popup_words, "ui-gallery": ui_gallery, "nofile": nofile, "session-kept": session_kept, "forge": forge(), "forge-signed-out": forge(token=False), "forge-suggest": forge(mode="suggest"), "forge-agent": forge_agent, "http-client": http_client,
            "agent-plan": agent(["plan"]), "agent-picker": agent_picker, "agent-picker-remote": agent_picker_remote, "agent-picker-browse": agent_picker_browse, "remote-hosts": remote_hosts, "project-known": project_known, "agent-ask": agent(["ask"]), "agent-write": agent(["write {w}"]), "agent-steps": agent(["steps {f}"]),
            "agent-many": agent(["plan", "ask", "loop", "hello", "die"]), "pictures": pictures, "links": links, "terminal": terminal, "agent-terminal-claude": agent_terminal("claude"), "jj": jj_repo, "lsp": lsp, "status-colours": status_colours, "debugging": debugging, "testing": testing, "project": project, "status-hidden": status_hidden, "mixed-sizes": mixed_sizes, "markdown-live": markdown_live, "notes-backlinks": notes_backlinks, "agenda": agenda, "packages-updates": packages_updates, "git-changes": git_changes, "git-log": git_log,
            "git-conflict": git_conflict, "git-conflict-other": git_conflict_other,
            "git-stash": git_stash, "git-history": git_history, "git-blame": git_blame, "git-rebase": git_rebase,
            "git-worktrees": git_worktrees, "git-pushing": git_pushing, "local-history": local_history, "board-proposed": board_proposed, "board-approved": board_approved, "board-chat": board_chat, "board-long-decision": board_long_decision, "board-long": board_long, "board-worktrees": board_worktrees}


def make(name, base):
    if name not in FIXTURES:
        raise SystemExit(f"no fixture {name}")
    return FIXTURES[name](base)


def stop(fx):
    for p in fx.get("procs", []):
        p.terminate()
        try:
            p.wait(5)
        except Exception:
            p.kill()
