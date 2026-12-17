# Configuring Vyne

Vyne is configured in Scheme: in an **init file** read when the server starts, and by
evaluating code while it runs.

## The init file

Put your code in `~/.config/vyne/init.scm`. The directory is, in order of preference:

1. `VYNE_CONFIG_DIR`
2. `vyne` under `XDG_CONFIG_HOME`
3. `~/.config/vyne`

A variable counts only if it holds an absolute path.

The first time you open [the window](gui.md) with no init file there, `vyne` writes one
holding the basic settings at their default values, ready to change. It never writes over a
file, and writes none while `VYNE_NO_INIT` is set. The command-line client writes none.
A setting written in the file stays at that value even if a later Vyne has another default.

```scheme
;; Fonts and look
(set-setting! 'font-family "JetBrains Mono")
(set-setting! 'font-size 15)
(set-setting! 'cursor-shape 'bar)

;; A command of your own, on a key
(define-command 'greet 'user "Say hello." "C-c g"
  (lambda (cx) (message! cx "Hello")))
(bind-key "C-c g" 'greet)
```

Change the `font-family` to a font you have: `vyne --list-fonts` lists them.

The server reads the file once, as it starts. After changing it, either
[evaluate it](#trying-code-while-vyne-runs) or [stop the server](running.md#the-server) and
open Vyne again.

### When it goes wrong

The server starts all the same. The message area of every window says
`init file failed:`, the line and start of each form that failed, and why, and `C-h e`
shows the messages again. A form that fails is left, and the forms after it are still
run. Where the brackets or a string are not closed, the forms before that one are run and
nothing from it on. If a name is defined nowhere, the forms are run one at a time, so a
form that used that name fails and the others work. A file still running after 10 seconds
is stopped.

To start without your init file, set `VYNE_NO_INIT` to anything:

```sh
vyne stop
VYNE_NO_INIT=1 vyne
```

The variable matters to the program that starts the server, so stop a running one first.

To start with no [package](packages.md#when-a-package-is-broken) either, set `VYNE_SAFE`
instead.

## Trying code while Vyne runs

[Changing Vyne while it runs](live.md) walks through this with examples.

| Press | To |
|---|---|
| `M-:` | Type an expression and see its value |
| `C-c C-b` | Evaluate the whole buffer, such as your init file |
| `C-c C-r` | Evaluate the selected text |

`M-:` lists what you evaluated before, the latest first, and what you type narrows the
list. `RET` runs what you typed. To run an earlier expression, move to it with `C-n` or
down first, or press `TAB` there to change it before you run it. The list is kept from one
run to the next if you [save your history](prompts.md#saved-history).

Changes apply at once, in every window. `cx` stands for what a command is given, so
`(message! cx (buffer-name cx))` works. If the code says something and has no value of its
own, you see what it said; otherwise you see the value, or `Evaluated`. `C-g` stops code
that is taking too long.

What you define this way lasts until the server stops, which by default is when you
[close the last window](running.md#coming-back). To keep it, put it in the init file.

## Fonts

| Setting | Starts as | Is |
|---|---|---|
| `font-family` | `""` | The editor font; empty for Menlo |
| `font-weight` | `400` | From 100 (thin) to 900 (black), if the font has it |
| `font-style` | `"normal"` | `"normal"` or `"italic"` |
| `font-size` | `14` | In pixels |
| `line-height` | `24` | In pixels; raised if the font would not fit |
| `font-fallbacks` | `""` | Fonts tried for characters the font lacks, separated by commas |
| `ligatures` | `#f` | Whether the font may join characters |
| `font-features` | `""` | OpenType features, such as `"ss01, zero, cv05=2"` |
| `interface-font-family` | `""` | The font of menus and the status line; empty for the editor font |
| `interface-font-size` | `0` | Its size; 0 for the editor's |
| `text-rendering` | `"system"` | `"grayscale"`, `"subpixel"` or `"system"`, the system's choice. No visible effect on the Mac tried |
| `text-scale` | `0` | Steps of a tenth larger, or smaller if negative |

```scheme
(set-setting! 'font-family "Monaco")
(set-setting! 'font-fallbacks "Apple Color Emoji, PingFang SC")
(set-setting! 'interface-font-size 13)
```

If a font you name is not installed, Menlo is used and the message area says so.

A fallback is used only for characters the editor font has no shape for. A font with its
own plain shape for a symbol such as `✅` shows that one rather than the colour emoji.

On the one Mac tried, `text-rendering` made no difference to images drawn of the window,
whichever value it had. It has not been compared on a screen.

### Making text larger or smaller

| Press | To |
|---|---|
| `C-x C-=` or `C-x C-+` | Make text a step larger |
| `C-x C--` | Make it a step smaller |
| `C-x C-0` | Go back to the size set |

This changes every window of the server.

## The window

| Setting | Starts as | Is |
|---|---|---|
| `cursor-shape` | `"block"` | `"block"`, `"bar"` or `"underline"` |
| `editing-state` | `""` | What the [status line](status-line.md) reads as the editing state; Evil sets it for its states |
| `cursorline` | `"row"` | What of the [cursor's line](themes.md#the-cursors-line) is marked: `"row"`, `"text"`, `"number"` or `"off"` |
| `cursorline-unfocused` | `#f` | Whether windows without the keyboard mark theirs too |
| `line-numbers` | `"absolute"` | [Beside each line](themes.md#line-numbers): `"absolute"`, `"relative"` or `"off"` |
| `cursor-blink` | `#f` | Whether the cursor blinks |
| `smooth-scrolling` | `#t` | Whether the window scrolls by [parts of a line, and slides when it jumps](themes.md#scrolling) |
| `show-whitespace` | `#f` | Whether [spaces and tabs are marked](themes.md#blanks-and-indentation) |
| `indent-guides` | `0` | Columns between [lines through indentation](themes.md#blanks-and-indentation); 0 draws none |
| `scroll-margin` | `0` | [Lines kept around the cursor](themes.md#scrolling) |
| `git-indicators` | `#t` | Whether [what has changed since the last commit](git.md) is shown; Git is not run for it otherwise |
| `wrap` | `#f` | Whether [long lines](themes.md#long-lines) go on to further rows |
| `fold-markers` | `#f` | Whether the margin [marks the lines that start a fold](syntax.md#folding) |
| `wrap-keeps-indent` | `#t` | Whether those rows [start at the line's indentation](themes.md#long-lines) |
| `grammar` | `""` | The [grammar](syntax.md#choosing-a-buffers-grammar) a buffer is parsed by; set it by mode or pattern |
| `grammar-directory` | `""` | Where [your own grammars](syntax.md#grammars-of-your-own) are built; empty is with Vyne's state |
| `comment-string` | `""` | How [a comment is written](syntax.md#comments), such as `"// %s"`; set it by mode or pattern |
| `indent-unit` | `"    "` | One step of [indentation](syntax.md#indentation): spaces or a tab; set it by mode or pattern |
| `tab-width` | `8` | Columns between [tab stops](syntax.md#tabs-and-spaces), 1 to 16 |
| `auto-pairs` | `"()[]{}\"\""` | The characters [typed in pairs](editing.md#brackets-and-quotes-in-pairs); set it by mode or pattern |
| `smart-indent` | `#t` | Whether [lines are indented as you type](syntax.md#indentation), with a grammar or without |
| `evil` | `#f` | Whether [Vim's way of editing](evil.md) is used; `evil-mode` switches it while Vyne runs |
| `evil-leader` | `"SPC"` | Evil's [leader key](evil.md#the-leader-keys), which `evil-leader-bind` begins its keys with; set it before binding them |
| `evil-local-leader` | `"M-SPC"` | Evil's local leader key, for `evil-local-leader-bind` |
| `self-insert` | `#t` | Whether a key nothing is bound to types its character; Evil turns it off where keys are commands |
| `project-markers` | `"Cargo.toml,package.json,go.mod,pyproject.toml,pubspec.yaml,.project"` | Files that make [a project's root](projects.md#which-project-a-file-is-in) where no version control does |
| `project-state-directory` | `""` | Where [known projects](projects.md#where-it-is-kept) are kept; empty is with Vyne's state |
| `compile-shell` | `"/bin/sh"` | The shell that runs [compile commands](processes.md#running-a-command) |
| `window-padding` | `4` | Space above and left of the text, in pixels |
| `margin-width` | `2` | Columns of [the margin](themes.md#the-margin) where signs are shown |
| `title-bar` | `#t` | Whether [the window](gui.md#how-the-window-looks) has a title bar and its buttons |
| `scrollbar` | `#f` | Whether a window [marks which lines it shows](gui.md#scrollbars-dividers-and-prompts) |
| `repeat-mode` | `#t` | Whether [repeat maps](repeat-maps.md) work: the keys of a map alone after one of its commands |
| `tab-line` | `#t` | Whether each window has a [line of tabs](tabs.md) |
| `status-line` | `#t` | Whether each window has its [status line](status-line.md) |
| `status-line-style` | `'nano` | How [the status line looks](status-line.md#the-classic-style-and-where-the-line-stands): `'nano` or `'classic` |
| `status-line-position` | `'auto` | Where it stands: `'top`, `'bottom`, or `'auto` for what its style has |
| `workspace-line` | `#t` | Whether the [bar of workspaces](workspaces.md) is shown |
| `workspace-label` | `"{number} {name}"` | What a [workspace](workspaces.md) reads in the bar |
| `prompt-position` | `'bottom` | Where [prompts are](gui.md#scrollbars-dividers-and-prompts): `'bottom` or `'top` |
| `window-opacity` | `100` | How opaque the window is behind the text, in percent, from 20 |
| `window-blur` | `#f` | Whether what shows through is blurred |
| `window-limit` | `2` | How many windows [showing a buffer comes to](display-rules.md#how-many-windows) at most |
| `window-width`, `window-height` | `0`, `0` | The size a window opens at, in pixels; 0 is the usual |
| `which-key` | `#t` | Whether [the keys that can follow](which-key.md) are shown |
| `which-key-delay` | `500` | How long after a prefix, in milliseconds |
| `documentation-at-cursor` | `#t` | Whether [what is at the cursor](help.md#at-the-cursor) is described |
| `keep-server-running` | `#f` | Whether [the server stays](running.md#coming-back) when its last client leaves |
| `directory-view` | `"dired"` | What opening a directory shows: a [listing](dired.md), `"dired"`, or the [explorer](explorer.md), `"explorer"` |
| `explorer-follow` | `#t` | Whether [the explorer moves](explorer.md#staying-up-to-date) to the file you come to |
| `save-history` | `#f` | Whether [answers to prompts are saved](prompts.md#saved-history) for the next run |
| `language-servers` | `#t` | Whether [language servers](language-servers.md) run for the files they serve. A server may run a project's own code |
| `python-language-server` | `""` | Which of [Python's servers](language-servers.md#several-servers-for-one-language) runs: `ty`, `pyrefly`, `basedpyright` or `pyright`. Empty runs the first found on `PATH` |
| `python-language-servers-together` | `#f` | Whether every Python server found runs, not only the first |
| `symbol-highlights` | `#t` | Whether [the other uses of what is at the cursor](language-servers.md#other-uses-of-a-name) are marked |
| `inlay-hints` | `#f` | Whether [types and argument names](language-servers.md#inlay-hints) are written in the text |
| `code-lenses` | `#t` | Whether what a language server [offers beside lines](language-servers.md#code-lenses) is shown |
| `format-on-type` | `#f` | Whether a language server [lays out what you type](language-servers.md#as-you-type) |
| `signature-help` | `#t` | Whether [a function's signature](language-servers.md#signatures) is shown as its arguments are typed |
| `completion` | `#t` | Whether [completions](completion.md) are offered as a word is typed |
| `completion-characters` | `"_"` | What words [are made of](completion.md#what-a-word-is) beside letters and digits |
| `semantic-highlighting` | `#t` | Whether text is [coloured by what a language server knows](language-servers.md#colours) of it |
| `preview-server-changes` | `#f` | Whether [a server's changes are shown](language-servers.md#seeing-changes-first) before they are made |
| `completion-documentation` | `#f` | Whether [what is said of the chosen completion](completion.md#documentation) is shown |
| `read-only-libraries` | `#t` | Whether [a library's file you jump to](language-servers.md#libraries) is opened read-only |
| `completion-icons` | `#t` | Whether [each completion has a symbol](completion.md#symbols) for what it is |
| `inline-diagnostics` | `#t` | Whether what a language server says is [written in the text](language-servers.md#diagnostics) |
| `inline-diagnostics-style` | `"end"` | Where it is written: `"end"` of the line, or `"under"` it, on rows of their own pointing at the column |
| `inline-diagnostics-lines` | `"all"` | Which lines have it written: `"all"`, or `"current"` for the cursor's only |
| `diagnostic-error-sign` | `"✖"` | The symbol [beside a line](language-servers.md#diagnostics) with an error; `""` shows none |
| `diagnostic-warning-sign` | `"▲"` | The symbol beside a line with a warning |
| `diagnostic-info-sign` | `"●"` | The symbol beside a line with a note |
| `diagnostic-hint-sign` | `"·"` | The symbol beside a line with a hint |
| `save-workspaces` | `#t` | Whether [workspaces](workspaces.md#between-runs), with their windows and files, are there again the next time Vyne runs |
| `session-restore` | `'ask` | Whether [the last session](sessions.md) is offered on the start screen (`'ask`), brought back as Vyne starts (`'always`) or only by `session-restore` (`'never`) |
| `clipboard` | `#t` | Whether killing and yanking [reach the system's clipboard](killing.md#the-systems-clipboard) |

Colours and the other sizes are in [themes and settings](themes.md).

## Limits

- Fonts cannot be set per face, language or buffer, and italic is not a setting.
- `font-features`, `font-fallbacks` and `text-rendering` are passed to the system's text
  drawing; their effect has not been checked on a screen.
- If the Scheme engine has to be rebuilt after a fault in Vyne, your settings, commands and
  keys are lost until the server is started again.
