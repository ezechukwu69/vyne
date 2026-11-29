# Modes and hooks

A **mode** says what a buffer is edited as. Each buffer has one **major mode**, such as
Rust or Scheme, and any number of **minor modes**, each on or off. The status line shows
their names.

## The modes there are

| Mode | For | Command |
|---|---|---|
| Fundamental | Anything else | `fundamental-mode` |
| Text | `.txt`, `.md` | `text-mode` |
| Scheme | `.scm`, `*scratch*` | `scheme-mode` |
| Rust | `.rs` | `rust-mode` |

A file gets its mode from its name. To change a buffer's mode, press `M-x` and type the
mode's command; the buffer then keeps it. The built-in modes do not yet colour or indent
anything. In a Scheme buffer, `C-c C-c` evaluates the buffer.

To edit other files in a mode, put this in your [init file](configuration.md):

```scheme
(file-mode! "*.conf" "text-mode")   ; by ending
(file-mode! "Justfile" "text-mode") ; by whole name
```

## Keys of a mode

Keys bound in the keymap of a mode's name apply only in its buffers:

```scheme
(bind-key-in "rust-mode" "C-c C-f" "forward-word")
```

When the same key is bound in more than one place, the first of these wins: a minor mode
(the one turned on latest first), the major mode, then the global keys. In a
[prompt](prompts.md), modes' keys do not apply.

`C-h m` [lists the keys of the buffer's modes](help.md#a-modes-keys), and `C-u C-h m`
those of a mode you name.

## A mode of your own

```scheme
(define-major-mode "toml-mode" "TOML" "Edit this buffer as TOML." (list "*.toml"))

(define-minor-mode "shout-mode" "Shout" "Keys for shouting.")
(define-command "shout" "user" "Add an exclamation mark." "C-c !"
  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) "!")))
(bind-key-in "shout-mode" "C-c !" "shout")
```

Defining a mode also makes its command: `M-x toml-mode` uses the major mode, and
`M-x shout-mode` turns the minor mode on or off in the buffer.

In your code, `(major-mode cx)` and `(minor-modes cx)` say what is on, and
`set-major-mode!`, `set-minor-mode!` and `toggle-minor-mode!` change it.

## Hooks

A **hook** runs your code when something happens:

| Hook | Runs |
|---|---|
| `<mode>-hook`, such as `rust-mode-hook` | When a mode is turned on in a buffer |
| `file-opened-hook` | When a file has been opened |
| `before-save-hook` | [Before the buffer you are in is saved](#before-saving) |
| `file-saved-hook` | When a buffer has been written to its file |

```scheme
(add-hook! "text-mode-hook" "welcome"
  (lambda (cx) (message! cx (string-append "Writing " (buffer-name cx)))))

(remove-hook! "text-mode-hook" "welcome")
```

The name, here `"welcome"`, identifies what you added: adding under the same name again
replaces it, so evaluating your init file twice does not run it twice.

### Before saving

What `before-save-hook` changes is in the file. This one ends the file with a line break:

```scheme
(add-hook! "before-save-hook" "last-newline"
  (lambda (cx)
    (define end (buffer-size cx))
    (when (and (> end 0) (not (equal? (buffer-substring cx (- end 1) end) "\n")))
      (replace! cx end end "\n"))))
```

- It runs for the buffer you are in, when a command saves it: `C-x C-s`, `C-x M-s`, or a
  command of yours that calls `save!`. It does not run if there is nothing to save.
- It does **not** run for `C-x C-w`, nor for buffers saved while you close them or quit.
- If it fails, the file is saved all the same, without the changes of that run;
  `C-h e` shows what went wrong. `C-g`, to stop one that takes too long, saves nothing.
- A save that the hook itself asks for does not run it again.

### After saving

`file-saved-hook` runs after the file is written, so what it changes is not in the file
until it saves again, with `save!`. A save that hooks make does not run the hook again.
This one tidies nothing and only says what was saved:

```scheme
(add-hook! "file-saved-hook" "say"
  (lambda (cx) (message! cx (string-append "Saved " (buffer-name cx)))))
```

Hooks run when a window shows the buffer, before anything you type next. `C-g` stops one
that takes too long. If one fails, the message area says `run-hooks:` and why, and none
of the edits made by that run of hooks happen.

See the [mode functions](reference/modes.md).

## Limits

- No hooks yet for closing or switching buffers, none after each command, and none when a
  mode is turned off.
- A buffer that no window shows runs its hooks when one first does.
- A mode cannot yet have its own settings, colours or indentation, and no mode makes
  another's behaviour its own.
