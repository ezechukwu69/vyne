#!/usr/bin/env python3
"""Drives the real Vyne window offscreen, scenario by scenario, and compares what it draws with
its baseline and with the design. See docs/checks/gui.md.

    scripts/gui-check/run.py [--only NAME...] [--bless] [--no-build] [--jobs N]
"""
import argparse
import colorsys
import fcntl
import concurrent.futures as futures
import html
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
OUT = ROOT / "target" / "gui-check"
TOOL = OUT / "imagetool"
# The canvases are the owner's and are not in every checkout: VYNE_DESIGN_CANVAS says where they are.
DESIGN = Path(os.environ.get("VYNE_DESIGN_CANVAS") or ROOT / "docs" / "design" / "canvas")
BASELINE = ROOT / "docs" / "checks" / "gui" / "baseline"
# Short, because a socket's path may not pass about 100 bytes.
WORK = Path("/tmp/vgc")
VYNE = ROOT / "target" / "debug" / "vyne"

sys.path.insert(0, str(HERE))
import fixtures  # noqa: E402


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def build(no_build):
    OUT.mkdir(parents=True, exist_ok=True)
    src = HERE / "imagetool.swift"
    if not TOOL.exists() or TOOL.stat().st_mtime < src.stat().st_mtime:
        r = sh(["/usr/bin/swiftc", "-O", str(src), "-o", str(TOOL)])
        if r.returncode:
            sys.exit("imagetool did not compile:\n" + r.stderr)
    if no_build:
        return
    env = dict(os.environ, CARGO_INCREMENTAL="0")
    cmd = ["cargo", "build", "-p", "vyne-cli", "--features", "capture", "-p", "vyne-tui",
           "-p", "vyne-acp", "--bins"]
    r = subprocess.run(cmd, cwd=ROOT, env=env)
    if r.returncode:
        sys.exit("cargo build failed")


def lock_run():
    """One run at a time on a machine: runs share /tmp/vgc/NAME, the shots and the report, so two at once
    (two terminals, two agents) delete each other's scratch directories and servers and fail scenarios
    that pass alone. The lock is the operating system's, so a killed run frees it."""
    OUT.mkdir(parents=True, exist_ok=True)
    global LOCK
    LOCK = open(OUT / "run.lock", "w")
    try:
        fcntl.flock(LOCK, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        print("another gui-check run is going: waiting for it to finish", flush=True)
        fcntl.flock(LOCK, fcntl.LOCK_EX)


def typed(c):
    """The key that types this character."""
    if c == " ":
        return "space"
    if c.isupper():
        return "shift-" + c.lower()
    return {"-": "-", "<": "shift-,", ">": "shift-.", ":": "shift-;", "\\": "\\"}.get(c, c)


def parse_size(text):
    w, h = text.split("x")
    return int(w), int(h)


def hex_colours(path):
    """The distinct colours in a design's CSS and inline styles, as (r, g, b)."""
    text = Path(path).read_text(errors="replace")
    found = set()
    for m in re.finditer(r"#([0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3})\b", text):
        h = m.group(1)
        if len(h) == 3:
            h = "".join(c * 2 for c in h)
        found.add(tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)))
    for m in re.finditer(r"rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)", text):
        found.add(tuple(int(x) for x in m.groups()))
    return found


def palette_drift(design_file, capture_png):
    wanted = hex_colours(design_file)
    r = sh([str(TOOL), "palette", str(capture_png)])
    have = []
    for line in r.stdout.split():
        pass
    for line in r.stdout.splitlines():
        h, _ = line.split()
        have.append(tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)))
    absent = [c for c in wanted
              if not any(max(abs(a - b) for a, b in zip(c, d)) <= 12 for d in have)]
    return len(wanted), sorted(absent)


def prepare(sc, tag):
    """Makes the scratch directory, fixture and environment of one run: nothing of the user's is in it."""
    base = WORK / tag
    if base.exists():
        shutil.rmtree(base)
    base.mkdir(parents=True)
    base.chmod(0o700)  # the socket's directory is to be nobody else's
    (base / "bin").mkdir()
    for tool in ("/usr/bin/git", "/opt/homebrew/bin/jj"):
        if Path(tool).exists():
            (base / "bin" / Path(tool).name).symlink_to(tool)
    fx = fixtures.make(sc.get("fixture", "project"), base)
    home = base / "home"
    env = {
        "PATH": f"{base / 'bin'}:/usr/bin:/bin:/usr/sbin:/sbin",
        "HOME": str(home),
        "TMPDIR": str(base / "tmp"),
        "VYNE_SOCKET": str(base / "s.sock"),
        "VYNE_CONFIG_DIR": str(base / "config"),
        "VYNE_STATE_DIR": str(base / "state"),
        "VYNE_DATA_DIR": str(base / "data"),
        "XDG_RUNTIME_DIR": str(base / "run"),
        "XDG_CONFIG_HOME": str(base / "xdg"),
        "GIT_CONFIG_GLOBAL": str(home / ".gitconfig"),
        "GIT_CONFIG_NOSYSTEM": "1",
        "TZ": "UTC",
        "LANG": "en_US.UTF-8",
        "VYNE_NO_TRAY": "1",
    }
    env.update(fx.get("env", {}))
    for d in ("tmp", "run", "config", "state", "data", "xdg"):
        (base / d).mkdir(exist_ok=True)
    (base / "config" / "init.scm").write_text(fx.get("init", ";; gui-check: nothing of the user's\n"))
    return fx, env, base


def substituted(sc, fx):
    keys = sc.get("keys", "")
    for k, v in fx.get("subst", {}).items():
        keys = keys.replace("{" + k + "}", v)
    return keys


def run_capture(sc, appearance, shot):
    """One capture of a scenario. Returns (ok, message)."""
    base = WORK / f"{sc['name']}-{appearance}"
    fx, env, base = prepare(sc, f"{sc['name']}-{appearance}")
    w, h = parse_size(sc.get("size", "1280x800"))
    keys = substituted(sc, fx)
    keys = re.sub(r"type\((.*?)\)", lambda m: " ".join(typed(c) for c in m.group(1)), keys)
    cmd = [str(VYNE), "--capture", str(shot), "--appearance", appearance,
           "--size", f"{w}x{h}"]
    if keys:
        cmd += ["--keys", keys]
    target = fx.get("file")
    if target:
        cmd.append(str(target))
    t0 = time.time()
    try:
        r = subprocess.run(cmd, cwd=fx.get("cwd", base), env=env, capture_output=True,
                           text=True, timeout=sc.get("timeout", 400))
        msg = (r.stdout + r.stderr).strip()
        ok = r.returncode == 0 and shot.exists()
    except subprocess.TimeoutExpired:
        ok, msg = False, "timed out"
    finally:
        fixtures.stop(fx)
        # A server that outlived its window is not left running.
        sock = base / "s.sock"
        if sock.exists():
            subprocess.run(["pkill", "-f", str(sock)], capture_output=True)
    return ok, f"{msg} ({time.time() - t0:.0f}s)"


def check_one(sc, appearance, bless, tuidir):
    name = sc["name"]
    tag = f"{name}-{appearance}"
    shot = OUT / "shots" / f"{tag}.png"
    shot.parent.mkdir(parents=True, exist_ok=True)
    if shot.exists():
        shot.unlink()
    res = {"name": name, "appearance": appearance, "tag": tag, "design": sc.get("design"),
           "about": sc.get("about", ""), "status": "fail", "note": "", "share": None}
    full = shot.with_name(shot.stem + "@2x.png")
    ok, msg = run_capture(sc, appearance, full)
    if ok:
        r = sh([str(TOOL), "shrink", str(full), str(shot)])
        full.unlink()
        if r.returncode:
            ok, msg = False, "shrink failed: " + r.stderr
    if not ok:
        res["note"] = "capture failed: " + msg[-1800:]
        return res
    base = BASELINE / f"{tag}.png"
    if bless:
        BASELINE.mkdir(parents=True, exist_ok=True)
        shutil.copy(shot, base)
        res["status"], res["note"] = "blessed", ""
    if not base.exists():
        res["note"] = "no baseline (run with --bless after looking at the capture)"
        return res
    diff = OUT / "diffs" / f"{tag}.png"
    diff.parent.mkdir(parents=True, exist_ok=True)
    r = sh([str(TOOL), "diff", str(shot), str(base), str(diff)]
           + [",".join(map(str, m)) for m in sc.get("mask", [])])
    parts = r.stdout.split()
    if not parts:
        res["note"] = "diff failed: " + r.stderr
        return res
    res["share"] = float(parts[0])
    limit = sc.get("threshold", 0.003)
    res["status"] = "pass" if res["share"] <= limit else "fail"
    if res["status"] == "fail":
        res["note"] = f"{res['share']:.2%} of pixels differ from the baseline (limit {limit:.2%}) {' '.join(parts[1:])}"
    return res


def render_designs(scs):
    (OUT / "design").mkdir(exist_ok=True)
    todo = {}
    for sc in scs:
        d = sc.get("design")
        if d:
            todo[d] = parse_size(sc.get("design_size", "1280x800"))
    def one(item):
        d, (w, h) = item
        png = OUT / "design" / (d.replace(".dc.html", "") + ".png")
        src = DESIGN / d
        if not png.exists() or png.stat().st_mtime < src.stat().st_mtime:
            r = sh([str(TOOL), "render-html", str(src), str(png), f"{w}x{h}"])
            if r.returncode:
                print("design render failed", d, r.stderr)
        return d
    with futures.ThreadPoolExecutor(4) as ex:
        list(ex.map(one, todo.items()))


def img(path, label):
    if not path or not Path(path).exists():
        return f"<div class=none>{html.escape(label)}: none</div>"
    rel = os.path.relpath(path, OUT)
    return f"<figure><a href='{rel}'><img loading=lazy src='{rel}'></a><figcaption>{html.escape(label)}</figcaption></figure>"


def swatch(c):
    return f"<span class=sw style='background:rgb{c}' title='#{c[0]:02x}{c[1]:02x}{c[2]:02x}'></span>"


def report(results, text_results):
    rows, cards = [], []
    for r in results:
        drift = ""
        if r.get("drift"):
            n, absent = r["drift"]
            drift = f"{len(absent)}/{n}"
        share = "" if r["share"] is None else f"{r['share']:.3%}"
        rows.append(f"<tr class={r['status']}><td><a href='#{r['tag']}'>{r['tag']}</a></td>"
                    f"<td>{r['design'] or ''}</td><td>{r['status']}</td><td>{share}</td><td>{drift}</td></tr>")
        d = r["design"]
        dpng = OUT / "design" / (d.replace(".dc.html", "") + ".png") if d else None
        absent = ""
        if r.get("drift"):
            absent = "<div class=drift>Design colours not in the capture: " + (
                "".join(swatch(c) for c in r["drift"][1][:60]) or "none") + "</div>"
        cards.append(f"<section id='{r['tag']}' class={r['status']}><h2>{r['tag']} "
                     f"<small>{r['status']} {share}</small></h2><p>{html.escape(r['about'])}</p>"
                     f"<p class=note>{html.escape(r['note'])}</p><div class=row>"
                     + img(dpng, "design") + img(OUT / "shots" / f"{r['tag']}.png", "capture")
                     + img(OUT / "diffs" / f"{r['tag']}.png", "diff against baseline")
                     + f"</div>{absent}</section>")
    for t in text_results:
        rows.append(f"<tr class={t['status']}><td><a href='#{t['tag']}'>{t['tag']}</a></td>"
                    f"<td>{t['design'] or ''}</td><td>{t['status']}</td><td></td><td></td></tr>")
        cards.append(f"<section id='{t['tag']}' class={t['status']}><h2>{t['tag']} <small>{t['status']}</small></h2>"
                     f"<p>{html.escape(t['about'])}</p><p class=note>{html.escape(t['note'])}</p>"
                     + "<div class=row>" + img(OUT / "design" / (t["design"].replace(".dc.html", "") + ".png") if t["design"] else None, "design")
                     + f"<figure><a href='tui/{t['tag']}.html'><pre>{t['html']}</pre></a><figcaption>terminal screen, drawn by vyne tui</figcaption></figure></div></section>")
    bad = sum(1 for r in results + text_results if r["status"] not in ("pass", "blessed"))
    page = f"""<!doctype html><meta charset=utf-8><title>Vyne GUI check</title><style>
body{{font:14px -apple-system,sans-serif;background:#111;color:#ddd;margin:20px}}
table{{border-collapse:collapse}}td,th{{padding:3px 10px;border-bottom:1px solid #333;text-align:left}}
tr.pass td:nth-child(3),tr.blessed td:nth-child(3){{color:#7c7}}tr.fail td:nth-child(3){{color:#f66}}
section{{margin:30px 0;padding-top:10px;border-top:1px solid #444}}.row{{display:flex;gap:12px}}
figure{{margin:0;flex:1;min-width:0}}img{{width:100%;border:1px solid #333}}figcaption{{color:#999}}
.note{{color:#f96}}.sw{{display:inline-block;width:16px;height:16px;margin:1px;border:1px solid #666}}
pre{{background:#101218;padding:10px;overflow:auto;font:12px/1.15 Menlo,monospace}}small{{color:#999}}a{{color:#8bf}}.none{{flex:1;color:#777}}
</style><h1>Vyne GUI check: {len(results) + len(text_results) - bad} ok, {bad} not</h1>
<table><tr><th>scenario<th>design<th>result<th>differs from baseline<th>design colours absent</tr>{''.join(rows)}</table>
{''.join(cards)}"""
    (OUT / "report.html").write_text(page)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", nargs="*", default=[])
    ap.add_argument("--bless", action="store_true")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--jobs", type=int, default=4)
    a = ap.parse_args()
    cfg = tomllib.loads((HERE / "scenarios.toml").read_text())
    scs = cfg["scenario"]
    # A scenario with `skip = "why"` is off, not deleted: take the key out to run it again.
    scs = [s for s in scs if not s.get("skip")]
    names = {s["name"] for s in scs}
    for n in a.only:
        if n not in names:
            sys.exit(f"no scenario {n}")
    if a.only:
        scs = [s for s in scs if s["name"] in a.only]
    t0 = time.time()
    lock_run()
    build(a.no_build)
    if not a.only:
        # So that nothing of a scenario that has gone shows in the report.
        for d in ("shots", "diffs", "tui"):
            shutil.rmtree(OUT / d, ignore_errors=True)
    WORK.mkdir(exist_ok=True)
    gui = [s for s in scs if s.get("kind", "gui") == "gui"]
    tui = [s for s in scs if s.get("kind") == "tui"]
    render_designs(scs)
    jobs = [(s, ap_) for s in gui for ap_ in s.get("appearances", ["dark"])]
    import tuicheck
    results, text_results = [], []
    with futures.ThreadPoolExecutor(a.jobs) as ex:
        waiting = [ex.submit(check_one, s, ap_, a.bless, None) for s, ap_ in jobs]
        waiting += [ex.submit(tuicheck.check, s, a.bless, ROOT, OUT, WORK, prepare) for s in tui]
        for done in futures.as_completed(waiting):
            res = done.result()
            if "screen" in res:
                text_results.append(res)
            else:
                shot = OUT / "shots" / f"{res['tag']}.png"
                if res["design"] and shot.exists():
                    res["drift"] = palette_drift(DESIGN / res["design"], shot)
                results.append(res)
            print(f"{res['status']:8} {res['tag']:40} {res['note'][:1800]}", flush=True)
    results.sort(key=lambda r: [s["name"] for s in scs].index(r["name"]))
    text_results.sort(key=lambda r: r["tag"])
    report(results, text_results)
    bad = [r for r in results + text_results if r["status"] not in ("pass", "blessed")]
    print(f"{len(results) + len(text_results) - len(bad)} ok, {len(bad)} not; {time.time() - t0:.0f}s; {OUT / 'report.html'}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
