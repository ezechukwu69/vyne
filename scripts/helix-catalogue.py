#!/usr/bin/env python3
"""Writes Vyne's catalogue of languages from a checkout of Helix.

    python3 scripts/helix-catalogue.py PATH-TO-HELIX

From Helix's languages.toml and runtime/queries it writes:

- crates/vyne-syntax/catalogue/GRAMMAR/*.scm: each catalogued grammar's highlight,
  injection and text-object queries, with Helix's `; inherits:` lines filled in.
- crates/vyne-syntax/src/catalogue/table.rs: where each grammar's source is, and its queries.
- crates/vyne-script/src/catalogue.scm: a major mode for each language Vyne has none
  for, with its file names, comment form, grammar and language servers.
- docs/site/keys.md: the table of those modes, between its helix-catalogue lines.

Languages Vyne already has a mode for keep it. A language whose grammar is compiled
into Vyne uses that grammar and its queries. Helix's queries are MPL-2.0.
"""

import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
QUERIES = ROOT / "crates/vyne-syntax/catalogue"
TABLE = ROOT / "crates/vyne-syntax/src/catalogue/table.rs"
SCHEME = ROOT / "crates/vyne-script/src/catalogue.scm"
COMMANDS = ROOT / "crates/vyne-script/src/commands.scm"
KEYS = ROOT / "docs/site/keys.md"

# Helix's name of a language Vyne has a mode for, and that mode; None for one that is
# no file's language.
KNOWN = {
    "bash": "sh-mode",
    "c": "c-mode",
    "cpp": "c++-mode",
    "css": "css-mode",
    "dart": "dart-mode",
    "diff": "diff-mode",
    "env": "env-mode",
    "git-commit": "git-commit-mode",
    "go": "go-mode",
    "gomod": "go-mod-mode",
    "gowork": "go-work-mode",
    "html": "html-mode",
    "javascript": "javascript-mode",
    "jsdoc": "jsdoc-mode",
    "json": "json-mode",
    "jsonc": "jsonc-mode",
    "markdown": "markdown-mode",
    "markdown.inline": None,
    "comment": None,
    "python": "python-mode",
    "regex": "regex-mode",
    "rust": "rust-mode",
    "scheme": "scheme-mode",
    "toml": "toml-mode",
    "tsx": "tsx-mode",
    "typescript": "typescript-mode",
    "vue": "vue-mode",
    "yaml": "yaml-mode",
}

# Helix's grammars that are compiled into Vyne, with Vyne's name for each.
BUILT = {
    "bash": "bash",
    "c": "c",
    "comment": "comment",
    "cpp": "cpp",
    "css": "css",
    "dart": "dart",
    "diff": "diff",
    "gitcommit": "gitcommit",
    "go": "go",
    "gomod": "gomod",
    "gowork": "gowork",
    "javascript": "javascript",
    "jsdoc": "jsdoc",
    "json": "json",
    "jsonc": "jsonc",
    "markdown": "markdown",
    "markdown_inline": "markdown-inline",
    "python": "python",
    "regex": "regex",
    "rust": "rust",
    "scheme": "scheme",
    "toml": "toml",
    "tsx": "tsx",
    "typescript": "typescript",
    "vue": "vue",
    "yaml": "yaml",
}

# The language servers Vyne declares itself.
DECLARED = {
    "basedpyright", "bash", "clangd", "css", "dart", "gopls", "html", "json", "pyrefly",
    "pyright", "rust-analyzer", "taplo", "ty", "typescript", "typescript-vue", "vue", "yaml",
}

# Grammars for languages Helix lists without one, found elsewhere. Their highlights are
# their own, as Helix has none.
EXTRA = {
    "idris": {"name": "idris", "source": {
        "git": "https://github.com/kayhide/tree-sitter-idris",
        "rev": "5104c80fda9cb767f8d8000452c38ddf09ecb382"}},
    "cabal": {"name": "cabal", "source": {
        "git": "https://github.com/thomasvergne/tree-sitter-cabal",
        "rev": "1762ded13e5351c0bc662a2273d523b80d314b4e"}},
}

# Queries written for Vyne, for a grammar that comes with none. The earlier pattern
# counts, as in Helix's.
OWN_QUERIES = {
    ("cabal", "highlights.scm"): """(comment) @comment
"cabal-version" @keyword
(spec_version) @constant.numeric
["if" "elseif" "else"] @keyword.control.conditional
(section_type) @keyword
(section_name) @namespace
(field_name) @attribute
(condition) @function
":" @punctuation.delimiter
""",
}

# Languages Helix gives no grammar that read well with another's.
ALIASES = {"llvm-mir-yaml": "yaml"}

# Patterns of Helix's queries that the Tree-sitter Vyne is built with will not
# read, by language and file, with what takes their place.
FIXES = {
    ("solidity", "highlights.scm"): [
        # An anchor at the end of a group.
        ("((expression (identifier)) @type .))", "((expression (identifier)) @type))"),
    ],
}

# The query files kept. Helix's indents and tags are written for its own engine.
KEPT = ["highlights.scm", "injections.scm", "textobjects.scm"]

# Short names said as letters, for the titles of modes.
UPPER = {
    "awk", "cel", "csv", "cue", "dbml", "dtd", "elm", "glsl", "gn", "hcl", "hlsl", "html",
    "http", "ini", "jq", "jsx", "kdl", "ld", "llvm", "lpf", "mlir", "nasm", "pem", "php",
    "po", "prql", "psv", "qml", "ron", "rst", "scss", "sml", "sql", "tcl", "tsq", "tsv",
    "wat", "wast", "wgsl", "wit", "xml", "xtc",
}


def scheme(text):
    """A Scheme string."""
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def title(name):
    if name in UPPER:
        return name.upper()
    words = re.split(r"[-_.]", name)
    return " ".join(word[:1].upper() + word[1:] for word in words if word)


def query(helix, language, file, seen=()):
    """A query of a language with what it inherits filled in, or None."""
    path = helix / "runtime/queries" / language / file
    if not path.is_file() or language in seen:
        return None
    out = []
    for line in path.read_text().splitlines():
        found = re.match(r"^;+ *inherits *:? *(.*)$", line)
        if found:
            for other in found.group(1).split(","):
                inner = query(helix, other.strip(), file, seen + (language,))
                if inner:
                    out.append(inner)
            continue
        out.append(line)
    return "\n".join(out) + "\n"


def patterns(language, taken):
    """Vyne's file patterns for a language: an ending, or a whole name."""
    found = []
    for kind in language.get("file-types", []):
        if isinstance(kind, str):
            # Helix matches a string as an extension or as a whole name. As a whole
            # name only what looks like one, so that files called `f` or `run`
            # stay plain.
            named = (kind != kind.lower() and len(kind) >= 4) or "." in kind
            named = named or kind.endswith("file")
            written = [f"*.{kind}", kind] if named else [f"*.{kind}"]
        else:
            glob = kind["glob"]
            # Vyne matches a whole name or an ending only.
            rest = glob[1:] if glob.startswith("*") else glob
            if any(char in rest for char in "*?[{/"):
                continue
            written = [glob]
        found += [one for one in written if one not in taken and one not in found]
    return found


def comment(language):
    token = language.get("comment-token")
    tokens = language.get("comment-tokens")
    for one in (token, tokens):
        while isinstance(one, list):
            one = one[0] if one else None
        if one and not isinstance(token, str):
            token = one
    if token:
        return token + " %s"
    block = language.get("block-comment-tokens")
    if isinstance(block, list):
        block = block[0] if block else None
    if block:
        return f"{block['start']} %s {block['end']}"
    return ""


def taken_patterns():
    """The file patterns Vyne's own language modes have."""
    text = COMMANDS.read_text()
    found = set()
    for block in re.findall(r"\(%language-mode [^\n]*(?:\n  [^\n]*)*", text):
        found.update(re.findall(r'"([^"]+)"', block.split("(list", 1)[-1]))
    return found


def main():
    helix = Path(sys.argv[1]).resolve()
    commit = subprocess.run(
        ["git", "-C", str(helix), "rev-parse", "HEAD"], capture_output=True, text=True
    ).stdout.strip()
    data = tomllib.loads((helix / "languages.toml").read_text())
    grammars = {grammar["name"]: grammar for grammar in data["grammar"]}
    servers = data.get("language-server", {})
    languages = data["language"]
    grammars.update(EXTRA)
    for language in languages:
        if language["name"] in ALIASES:
            language["grammar"] = ALIASES[language["name"]]
    taken = taken_patterns()

    # The grammars to catalogue, each with the language whose queries it is given:
    # the one of its own name, or else the first that uses it.
    catalogued = {}
    for language in languages:
        name = language["name"]
        grammar = language.get("grammar", name)
        if grammar in BUILT or grammar not in grammars or KNOWN.get(name, "") is None:
            continue
        if grammar not in catalogued or name == grammar:
            catalogued[grammar] = name

    if QUERIES.exists():
        for old in sorted(QUERIES.rglob("*"), reverse=True):
            old.rmdir() if old.is_dir() else old.unlink()
    QUERIES.mkdir(parents=True, exist_ok=True)
    (QUERIES / "LICENSE-MPL").write_text((helix / "LICENSE").read_text())
    (QUERIES / "README.md").write_text(
        "# Queries from Helix\n\n"
        "Written by `scripts/helix-catalogue.py` from Helix's `runtime/queries` at\n"
        f"commit `{commit}`, with `; inherits:` lines filled in. They are under the\n"
        "Mozilla Public License 2.0, whose text is in `LICENSE-MPL`. Do not edit them:\n"
        "run the script again.\n"
    )

    rows = []
    missing = []
    for grammar, language in sorted(catalogued.items()):
        source = grammars[grammar]["source"]
        files = []
        for file in KEPT:
            text = query(helix, language, file) or OWN_QUERIES.get((grammar, file))
            if text is None:
                continue
            for wrong, right in FIXES.get((language, file), []):
                assert wrong in text, f"{language}/{file} no longer has {wrong}"
                text = text.replace(wrong, right)
            directory = QUERIES / grammar
            directory.mkdir(exist_ok=True)
            (directory / file).write_text(text)
            files.append(file)
        if "highlights.scm" not in files:
            missing.append(language)
        rows.append((grammar, source, files))

    TABLE.parent.mkdir(exist_ok=True)
    with TABLE.open("w") as out:
        out.write(
            "//! Written by `scripts/helix-catalogue.py` from Helix's languages.toml: do not\n"
            "//! edit. Where each grammar Vyne knows of but does not compile in comes from,\n"
            "//! and the queries it is given, which are Helix's (MPL-2.0).\n\n"
            "use super::Catalogued;\n\n"
            "pub(crate) static CATALOGUE: &[Catalogued] = &[\n"
        )
        for grammar, source, files in rows:
            queries = "".join(
                f'            ("{file}", include_str!("../../catalogue/{grammar}/{file}")),\n'
                for file in files
            )
            out.write(
                "    Catalogued {\n"
                f"        name: {json.dumps(grammar)},\n"
                f"        from: {json.dumps(source['git'])},\n"
                f"        revision: {json.dumps(source['rev'])},\n"
                f"        subdirectory: {json.dumps(source.get('subpath', ''))},\n"
                f"        queries: &[\n{queries}        ],\n"
                "    },\n"
            )
        out.write("];\n")
    subprocess.run(["rustfmt", "--edition", "2024", str(TABLE)], check=True)

    modes = []
    declared = {}
    for language in languages:
        name = language["name"]
        grammar = language.get("grammar", name)
        if name in KNOWN:
            continue
        mode = f"{name}-mode"
        own_grammar = BUILT.get(grammar, grammar if grammar in catalogued else "")
        files = patterns(language, taken)
        taken.update(files)
        modes.append(("mode", mode, title(name), own_grammar, comment(language), files))
        for entry in language.get("language-servers", []):
            server = entry if isinstance(entry, str) else entry["name"]
            if "command" not in servers.get(server, {}):
                continue
            own = server if server not in DECLARED else f"{server}-catalogue"
            held = declared.setdefault(own, {"server": servers[server], "modes": [], "roots": []})
            held["modes"].append((mode, language.get("language-id", name)))
            for root in language.get("roots", []):
                if root not in held["roots"]:
                    held["roots"].append(root)

    with SCHEME.open("w") as out:
        out.write(
            ";; Written by scripts/helix-catalogue.py from Helix's languages.toml: do not edit.\n"
            ";; A major mode for each language Helix knows and Vyne had none for, with its\n"
            ";; files, comment form and grammar, which is fetched and built the first time a\n"
            ";; file of it is opened (syntax.scm), and the language servers Helix gives it.\n\n"
        )
        for mode in modes:
            _, name, mode_title, grammar, form, files = mode
            listed = " ".join(scheme(one) for one in files)
            out.write(
                f"(%language-mode {scheme(name)} {scheme(mode_title)} {scheme(grammar)} "
                f"{scheme(form)} (list {listed}))\n"
            )
        out.write("\n")
        for own, held in sorted(declared.items()):
            server = held["server"]
            command = [server["command"], *server.get("args", [])]
            listed = " ".join(scheme(word) for word in command)
            served = " ".join(f"(list {scheme(m)} {scheme(i)})" for m, i in held["modes"])
            roots = " ".join(scheme(root) for root in held["roots"])
            options = json.dumps(server["config"]) if "config" in server else ""
            tail = f"\n  \"\" {scheme(options)}" if options else ""
            out.write(
                f"(define-language-server! {scheme(own)} (list {listed})\n"
                f"  (list {served})\n  (list {roots}){tail})\n"
            )

    table = "| Command | Keys | What it does |\n|---|---|---|\n" + "".join(
        f"| `{mode[1]}` |  | Edit this buffer as {mode[2]}. |\n" for mode in modes
    )
    keys = KEYS.read_text()
    start, end = "<!-- helix-catalogue: start -->\n", "<!-- helix-catalogue: end -->"
    before, rest = keys.split(start)
    keys = before + start + table + end + rest.split(end, 1)[1]
    KEYS.write_text(keys)

    print(f"{len(rows)} grammars catalogued, {len(modes)} modes, {len(declared)} servers")
    if missing:
        print("no highlights, so the source's own are used:", ", ".join(missing))
    without = [l["name"] for l in languages if l.get("grammar", l["name"]) not in grammars]
    print("no grammar in Helix:", ", ".join(without))


if __name__ == "__main__":
    main()
