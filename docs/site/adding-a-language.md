# Adding a language

This page takes you through adding a language Vyne does not ship: a mode for its files,
a grammar to colour them and a language server to check them. Zig is the example. Each
step stands alone, so you can stop after any of them.

Everything here goes in your [init file](configuration.md). `C-c C-b` evaluates the
buffer, so a change takes effect without a restart.

## Its mode

A [major mode](modes.md) says what a buffer is edited as. Define one with its name, the
title the status line shows, a description and the files it is for:

```scheme
(define-major-mode 'zig-mode "Zig" "Edit this buffer as Zig." (list "*.zig"))
```

A file pattern is a whole file name, `*` and an ending, or `*` alone for whatever nothing
else matches. Defining the mode also makes the command `M-x zig-mode`. A file that
already has a mode of its own, such as a `.conf` you want to edit as Zig, can be given
this one with `file-mode!`:

```scheme
(file-mode! "*.zigon" 'zig-mode)
```

To run code when a buffer gets the mode, add to its hook, which is named for the mode:

```scheme
(add-hook! 'zig-mode-hook 'zig-setup
  (lambda (cx) (message! cx "Zig buffer")))
```

Settings that suit the language are given to the mode with `set-setting-for!`. Of
Vyne's own, `comment-string`, `indent-unit` and `tab-width` are the usual ones:

```scheme
(set-setting-for! (list 'mode 'zig-mode) 'comment-string "// %s")
(set-setting-for! (list 'mode 'zig-mode) 'indent-unit "    ")
```

See [Modes and hooks](modes.md) for more, and for the keys a mode can have of its own.

## Its grammar

A grammar is what colours the buffer, and finds its functions, parts and symbols. It is
a Tree-sitter grammar: see [Syntax](syntax.md) for what one gives you.

A grammar is native code, which **runs with all of your permissions**. Load only
grammars you trust.

### Say where it comes from

Name the grammar and the Git repository it is in, and if wanted a tag or commit to build.
A commit keeps what you run the same:

```scheme
(grammar-source! "zig" "https://github.com/tree-sitter-grammars/tree-sitter-zig" "v1.1.2")
```

The next time a window opens, Vyne fetches it with `git`, compiles it with your C
compiler (`cc`, or what `CC` and `CXX` name) and loads it. One built before is loaded at
once. `M-x install-grammar` builds one at any time and fetches it afresh: answer with the
declared name.

The source may also be a directory by its whole path, and a fourth argument names the
directory within the source that holds the grammar. If you have compiled one yourself,
load the library and the directory of its queries instead:

```scheme
(load-grammar! "zig" "~/grammars/zig.dylib" "~/grammars/zig/queries")
```

The queries are `highlights.scm`, which is required, `outline.scm`, `textobjects.scm`,
`indents.scm` and `injections.scm`. [Syntax](syntax.md#grammars-of-your-own) says what each does and where
a built grammar is kept.

### Link it to the mode

The setting `grammar` names a buffer's grammar. Give it to the mode:

```scheme
(set-setting-for! (list 'mode 'zig-mode) 'grammar "zig")
```

To give it to files by their names, whatever their mode, use a pattern, a regular
expression that the buffer's or file's name must match. A pattern counts before the mode:

```scheme
(set-setting-for! (list 'pattern "\\.zon$") 'grammar "zig")
```

### Add to its highlights

If the grammar leaves a part uncoloured, add a pattern to its queries, and give the name
it captures a face:

```scheme
(syntax-query! "zig" 'highlights "(builtin_identifier) @function.builtin")
(set-face! 'syntax.function.builtin 'foreground "#c678dd")
```

`syntax-query!` takes the grammar, the kind of query (`'highlights`, `'symbols`,
`'objects` or `'indents`) and the query. Check a pattern against the grammar's own node names
before you rely on it: [Syntax](syntax.md#colours) has more.

## Its language server

`define-language-server!` takes a name, the command as a list, the modes served (each
with what the protocol calls its language) and the files that mark a project's root:

```scheme
(define-language-server! "zls" (list "zls") (list (list "zig-mode" "zig")) (list "build.zig"))
```

The first root marker found above a file wins. Install the program so that it is on your
`PATH`; if it is missing, a message says so the first time.

Two more arguments can follow: a regular expression that a file's whole path must match
(`""` for every file) and the server's start-up options in JSON:

```scheme
(define-language-server! "zls" (list "zls") (list (list "zig-mode" "zig"))
  (list "build.zig" "build.zig.zon")
  ""
  "{\"enable_snippets\": true}")
```

Settings the server reads while it runs are also JSON. Say them after declaring the
server, since declaring it again drops them:

```scheme
(set-language-server-settings! "zls" "{\"zls\": {\"warn_style\": true}}")
```

To turn the server off for this language, declare it again with no command, or turn
servers off for the buffers of the mode:

```scheme
(define-language-server! "zls" (list) (list) (list))
(set-setting-for! (list 'mode 'zig-mode) 'language-servers #f)
```

[Language servers](language-servers.md#your-own-servers) has the rest: several servers
for one file, switching off single features and keeping a project from starting servers.

## Its debugger

A language can have a debug adapter in the same way. See
[your own adapters](debugging.md#your-own-adapters).

## The whole of it

This is everything above in one place. Put it in your init file:

```scheme
(define-major-mode 'zig-mode "Zig" "Edit this buffer as Zig." (list "*.zig"))
(set-setting-for! (list 'mode 'zig-mode) 'comment-string "// %s")
(set-setting-for! (list 'mode 'zig-mode) 'indent-unit "    ")

(grammar-source! "zig" "https://github.com/tree-sitter-grammars/tree-sitter-zig" "v1.1.2")
(set-setting-for! (list 'mode 'zig-mode) 'grammar "zig")
(set-setting-for! (list 'pattern "\\.zon$") 'grammar "zig")

(define-language-server! "zls" (list "zls") (list (list "zig-mode" "zig"))
  (list "build.zig"))
```

You need `git`, a C compiler and `zls` on your `PATH`.

## Checking it works

1. Evaluate the init file with `C-c C-b`, then open a window again (or run
   `M-x install-grammar` and answer `zig`) so that the grammar is built.
2. Open a `.zig` file. The status line shows `Zig`; `C-h m` describes the modes on in the
   buffer and lists their keys.
3. Is the text coloured? `M-:` evaluates Scheme in a prompt, where
   `(syntax-grammar cx)` gives the name of the grammar that parsed the buffer, `"zig"`, or
   `#f` if none has. `(grammar-names)` lists the grammars Vyne has.
4. Is the server running? Make a mistake on purpose and wait; `M-g n` goes to the next
   diagnostic. `C-c c g` (`view-language-server-log`) shows what the servers have said,
   including that a command is missing. `C-c c R` (`lsp-restart`) starts them again.
5. If the grammar is not built, `C-h e` shows what went wrong, such as a missing compiler.

See also [Syntax](syntax.md), [Language servers](language-servers.md) and
[Modes and hooks](modes.md).
