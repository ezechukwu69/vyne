# Configuring Vyne

Vyne is configured in Scheme: in an **init file** read when the server starts, and by
evaluating code while it runs.

## The init file

Put your code in `~/.config/vyne/init.scm`. The directory is, in order of preference:

1. `VYNE_CONFIG_DIR`
2. `vyne` under `XDG_CONFIG_HOME`
3. `~/.config/vyne`

A variable counts only if it holds an absolute path.

The first time you open [the window](gui.md) with no init file there, `vyne-gui` writes one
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

Change the `font-family` to a font you have: `vyne-gui --list-fonts` lists them.

The server reads the file once, as it starts. After changing it, either
[evaluate it](#trying-code-while-vyne-runs) or [stop the server](running.md#the-server) and
open Vyne again.

### When it goes wrong

The server starts all the same. The message area of every window says
`init file failed:` and why, and `C-h e` shows the messages again. A file with unbalanced
brackets, or using a name that is defined nowhere, does nothing at all. If something goes
wrong while the file runs, what it did before that stays. A file still running after 10
seconds is stopped.

To start without your init file, set `VYNE_NO_INIT` to anything:

```sh
vyne stop
VYNE_NO_INIT=1 vyne-gui
```

The variable matters to the program that starts the server, so stop a running one first.

## Trying code while Vyne runs

[Changing Vyne while it runs](live.md) walks through this with examples.

| Press | To |
|---|---|
| `M-:` | Type an expression and see its value |
| `C-c C-b` | Evaluate the whole buffer, such as your init file |
| `C-c C-r` | Evaluate the selected text |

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
| `line-height` | `22` | In pixels; raised if the font would not fit |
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
| `cursorline` | `"row"` | What of the [cursor's line](themes.md#the-cursors-line) is marked: `"row"`, `"text"`, `"number"` or `"off"` |
| `cursorline-unfocused` | `#f` | Whether windows without the keyboard mark theirs too |
| `line-numbers` | `"absolute"` | [Beside each line](themes.md#line-numbers): `"absolute"`, `"relative"` or `"off"` |
| `cursor-blink` | `#f` | Whether the cursor blinks |
| `show-whitespace` | `#f` | Whether [spaces and tabs are marked](themes.md#blanks-and-indentation) |
| `indent-guides` | `0` | Columns between [lines through indentation](themes.md#blanks-and-indentation); 0 draws none |
| `scroll-margin` | `0` | [Lines kept around the cursor](themes.md#scrolling) |
| `wrap` | `#f` | Whether [long lines](themes.md#long-lines) go on to further rows |
| `window-padding` | `4` | Space above and left of the text, in pixels |
| `title-bar` | `#t` | Whether [the window](gui.md#how-the-window-looks) has a title bar and its buttons |
| `scrollbar` | `#f` | Whether a window [marks which lines it shows](gui.md#scrollbars-dividers-and-prompts) |
| `prompt-position` | `'bottom` | Where [prompts are](gui.md#scrollbars-dividers-and-prompts): `'bottom` or `'top` |
| `window-opacity` | `100` | How opaque the window is behind the text, in percent, from 20 |
| `window-blur` | `#f` | Whether what shows through is blurred |
| `window-width`, `window-height` | `0`, `0` | The size a window opens at, in pixels; 0 is the usual |
| `which-key` | `#t` | Whether [the keys that can follow](which-key.md) are shown |
| `which-key-delay` | `500` | How long after a prefix, in milliseconds |
| `documentation-at-cursor` | `#t` | Whether [the function being typed](help.md#at-the-cursor) is described |
| `keep-server-running` | `#f` | Whether [the server stays](running.md#coming-back) when its last client leaves |
| `directory-view` | `"dired"` | What opening a directory shows: a [listing](dired.md), `"dired"`, or the [explorer](explorer.md), `"explorer"` |
| `explorer-follow` | `#t` | Whether [the explorer moves](explorer.md#staying-up-to-date) to the file you come to |
| `save-history` | `#f` | Whether [answers to prompts are saved](prompts.md#saved-history) for the next run |
| `clipboard` | `#t` | Whether killing and yanking [reach the system's clipboard](killing.md#the-systems-clipboard) |

Colours and the other sizes are in [themes and settings](themes.md).

## Limits

- Fonts cannot be set per face, language or buffer, and italic is not a setting.
- `font-features`, `font-fallbacks` and `text-rendering` are passed to the system's text
  drawing; their effect has not been checked on a screen.
- If the Scheme engine has to be rebuilt after a fault in Vyne, your settings, commands and
  keys are lost until the server is started again.
