# Modes and hooks

A **mode** says what a buffer is edited as. Each buffer has one **major mode**, such as
Rust or Scheme, and any number of **minor modes**, each on or off. The status line shows
their names.

## The modes there are

| Mode | For | Command |
|---|---|---|
| Fundamental | Anything else | `fundamental-mode` |
| Text | `.txt` | `text-mode` |
| Scheme | `.scm`, `*scratch*` | `scheme-mode` |
| Rust | `.rs` | `rust-mode` |
| HTML | `.html`, `.htm` | `html-mode` |
| TOML | `.toml` | `toml-mode` |
| Vue | `.vue` | `vue-mode` |

There is a mode for each language Vyne has a grammar for: see
[the list](syntax.md#grammars-there-are). HTML, TOML and Vue have none yet, so their
files are not coloured; [their servers](language-servers.md) work all the same.

A file gets its mode from its name. To change a buffer's mode, press `M-x` and type the
mode's command; the buffer then keeps it. A language's mode names its
[grammar](syntax.md), which colours the buffer, and says how its comments are written;
no mode indents yet. In a Scheme buffer, `C-c C-c` evaluates the buffer.

To edit other files in a mode, put this in your [init file](configuration.md):

```scheme
(file-mode! "*.conf" 'text-mode)   ; by ending
(file-mode! "Justfile" 'text-mode) ; by whole name
```

Four more are **input modes**: Vyne puts your keys in one for a while, whatever buffer you
are on.

| Mode | While | Keymap and hooks named |
|---|---|---|
| Prompt | A [prompt](prompts.md) is open | `minibuffer` |
| Isearch | You are [searching](search.md) | `isearch` |
| Argument | `C-u` or digits can still add to a command's argument | `universal-argument` |
| Completion | [Completions](completion.md) are offered for the word you are typing | `completion` |

You cannot turn them on, off or define others. `C-u C-h m` describes them.

## Keys of a mode

Keys bound in the keymap of a mode's name apply only in its buffers:

```scheme
(bind-key-in 'rust-mode "C-c C-f" 'forward-word)
```

When the same key is bound in more than one place, the first of these wins: a minor mode
(the one turned on latest first), the major mode, then the global keys. In a
[prompt](prompts.md), modes' keys do not apply.

`C-h m` [lists the keys of the buffer's modes](help.md#a-modes-keys), and `C-u C-h m`
those of a mode you name.

## A mode of your own

```scheme
(define-major-mode 'ini-mode "INI" "Edit this buffer as an INI file." (list "*.ini"))

(define-minor-mode 'shout-mode "Shout" "Keys for shouting.")
(define-command 'shout 'user "Add an exclamation mark." "C-c !"
  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) "!")))
(bind-key-in 'shout-mode "C-c !" 'shout)
```

Defining a mode also makes its command: `M-x ini-mode` uses the major mode, and
`M-x shout-mode` turns the minor mode on or off in the buffer.

In your code, `(major-mode cx)` and `(minor-modes cx)` say what is on, and
`set-major-mode!`, `set-minor-mode!` and `toggle-minor-mode!` change it.

## Hooks

A **hook** runs your code when something happens. Vyne runs these by itself: add to one,
and nothing else has to call it.

| Hook | Runs | `(hook-data cx)` |
|---|---|---|
| `<mode>-hook`, such as `rust-mode-hook` | When a mode is turned on in a buffer | |
| `<mode>-exit-hook` | When a mode is turned off in a buffer | |
| `session-started-hook` | When a window or terminal attaches to Vyne | |
| `buffer-switched-hook` | When the buffer you are on changes: your window shows another, or you move to a window or popup that does | The name of the buffer you came from |
| `buffer-killed-hook` | When you have killed a buffer | Its name, and its file's path |
| `text-changed-hook` | [After the text you look at changes](#hooks-that-follow-your-typing) | |
| `cursor-moved-hook` | After your cursor moves, or your window shows another buffer, or its top moves (the mouse wheel moves nothing else) | |
| `post-command-hook` | [After a command you gave has finished](#hooks-that-follow-your-typing) | The last command's name |
| `idle-hook` | When you pause for half a second | |
| `status-hook` | For the [status line](status-line.md): when your window turns to another buffer, you pause or a task of yours ends | |
| `file-opened-hook` | When a file has been opened | |
| `debug-event-hook` | When a [debug adapter](debugging.md#hooks-and-requests) sends an event other than output, or its session ends | The session's number, the event's name and its body as JSON |
| `diagnostics-changed-hook` | When what language servers or linters say is wrong has changed, in a buffer or a [file not open](language-servers.md#diagnostics) | |
| `before-save-hook` | [Before the buffer you are in is saved](#before-saving) | |
| `file-saved-hook` | When a buffer has been written to its file | |
| `directory-changed-hook` | When a file is added to, removed from or renamed in a directory a buffer [watches](reference/files.md), while a window shows the buffer, or when one next does | The buffer's name, and the directory |
| `minibuffer-hook`, `isearch-hook`, `universal-argument-hook`, `completion-hook` | [On coming into an input mode](#prompts-searches-and-arguments) | |
| The same ending `-exit-hook`, such as `isearch-exit-hook` | After leaving it | |

`hook-data` gives a list of strings, empty where the table says nothing. A string in it is
empty where there is nothing to say: the buffer you came from has gone, or the one killed
had no file.

```scheme
(add-hook! 'buffer-killed-hook 'say
  (lambda (cx) (message! cx (string-append "Killed " (car (hook-data cx))))))
```

```scheme
(add-hook! 'text-mode-hook 'welcome
  (lambda (cx) (message! cx (string-append "Writing " (buffer-name cx)))))

(remove-hook! 'text-mode-hook 'welcome)
```

The name, here `"welcome"`, identifies what you added: adding under the same name again
replaces it, so evaluating your init file twice does not run it twice.

### Before saving

What `before-save-hook` changes is in the file. This one ends the file with a line break:

```scheme
(add-hook! 'before-save-hook 'last-newline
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
(add-hook! 'file-saved-hook 'say
  (lambda (cx) (message! cx (string-append "Saved " (buffer-name cx)))))
```

### Hooks that follow your typing

`text-changed-hook`, `cursor-moved-hook`, `post-command-hook` and `idle-hook` run beside
your typing: no key ever waits for them.

```scheme
(add-hook! 'idle-hook 'size
  (lambda (cx) (message! cx (string-append (number->string (line-count cx)) " lines"))))
```

- `post-command-hook` runs after a command you gave has finished, typing included, and
  `hook-data` gives that command's name. Several commands before it runs make one run,
  told the last. Commands typed into a prompt, and those run by hooks and tasks, run
  none.
- Each sees the text and cursor as they were when it began. While one runs, what you do is
  gathered into one more run.
- It can change the text and show messages, and start a task (`start-task!`) whose command
  does the rest, which is how a list that follows the cursor shows what is under it; nothing else: no
  saving, prompting, killing or running of commands.
- Its edits are kept only if the text has not changed since it began. Its own edits do not
  run `text-changed-hook` or `cursor-moved-hook`.
- One that fails three times running, takes longer than two seconds or asks for something
  else is turned off, and the message area says so. Adding to the hook again turns it on.
  Turning a hook off stops everything added to it.

### Hooks that set one another off

A hook may do what runs a hook, such as switching buffers from `buffer-switched-hook`.
After 16 runs with nothing from you in between, Vyne says it has stopped running hooks and
runs no more until you do something.

### Hooks of your own

Name a hook as you like, add to it with `add-hook!`, and run it from your code with
`(run-hooks! cx 'my-hook)`. Vyne runs only the hooks in the table above.

A buffer's hooks run when a window shows it, before anything you type next. `C-g` stops one
that takes too long. If one fails, the message area says `run-hooks:` and why, and none
of the edits made by that run of hooks happen.

### Prompts, searches and arguments

A hook of coming in runs inside the mode. In a prompt, the buffer your code sees is the
prompt's input, and `(prompt-command cx)` says which command is asking:

```scheme
(add-hook! 'minibuffer-hook 'flex-buffers
  (lambda (cx)
    (when (equal? (prompt-command cx) "switch-to-buffer")
      (set-matching-style! cx "flex"))))
```

- The hook runs once for a prompt, not again as you move through directories in it. If one
  prompt follows another, it runs for each.
- An `-exit-hook` runs once no prompt or search is open, after the command that was given
  the answer. It sees the buffer you are then in. Several leavings before that run it once.
- What you type meanwhile waits for the hook, so keep these hooks short. `C-g` while one
  runs stops the hook and drops the waiting keys; the prompt or search stays.
- `completion-hook` runs each time a list of completions opens, which can be at any word
  you type, and keys wait for it too.

See the [mode functions](reference/modes.md).

## Limits

- `post-command-hook` is not run once for each command: a burst of keys is one run.
- Killing a buffer does not run the `-exit-hook` of its modes.
- Switching away and back before anything else happens can pass unnoticed.
- A buffer that no window shows runs its hooks when one first does.
- A mode cannot yet have its own indentation, and no mode makes another's behaviour
  its own.
