# Themes and settings

Vyne ships two themes, **Vyne Night** (dark) and **Vyne Day** (light), and the
[window](gui.md) follows your system's appearance between them. The command-line client
shows text only.

## Your own theme

A theme names faces. Each face is a list: its name, then `"foreground"` or
`"background"` with a colour, [`"weight"`](#weights) with a number, and any of `"bold"`,
`"italic"` and `"underline"`.

```scheme
(define-theme "midnight" "dark"
  (list (list "bg" "background" "#000000")
        (list "text" "foreground" "#e0e0e0")
        (list "keyword" "foreground" "#c99cf0" "bold")))

(set-setting! "theme-dark" "midnight")
```

A theme replaces the one of its name as a whole: faces it leaves out are not taken from
another theme. The face names are those of the
[design scheme](https://github.com/ezechukwu69/vyne/blob/main/docs/design/design-scheme.md#colours).

## One face of your own

To change a face without writing a theme:

```scheme
(set-face! "current-line" "background" "#202830")
```

It then looks so in every theme, light and dark, including those declared afterwards; the
attributes are those of `define-theme`. `(set-face! "current-line")`, with none, gives
the face back to the themes.

To colour the text a pattern matches, see [colouring text](font-lock.md).

## The cursor's line

The line the cursor is on is drawn in the face `current-line`. Choose how much of it, in
your init file or [while Vyne runs](live.md):

```scheme
(set-setting! "cursorline" "number")
```

| `cursorline` | Marks |
|---|---|
| `"row"` | The whole row, line number and all |
| `"text"` | The row beside the line numbers |
| `"number"` | The line number only |
| `"off"` | Nothing |

Only the window with the keyboard marks its line, unless `cursorline-unfocused` is `#t`.
Both settings can [differ by mode or buffer](#settings-for-some-buffers).

## Weights

A face can have a weight of its own, written as text from `"100"`, the thinnest, to
`"900"`:

```scheme
(set-face! "keyword" "foreground" "#c99cf0" "weight" "600")
```

`"bold"` instead means heavier than `font-weight`, whatever that is. A face that says
both goes by its weight. How many weights look different depends on the font: Menlo,
the font on a Mac unless you choose another, has only regular and bold. A face cannot yet
have a font family or size of its own.

## Line numbers

`(set-setting! "line-numbers" "relative")` shows beside each line how far it is from the
cursor's, which keeps its own number: the figure to give `C-u` before moving up or down
that far. `"off"` shows none and keeps no room for them, and `"absolute"`, the start,
numbers every line. It can [differ by mode or buffer](#settings-for-some-buffers).

## Settings for some buffers

`set-setting-for!` gives a setting another value in the buffers you say:

```scheme
(set-setting-for! (list "mode" "help-mode") "line-numbers" "off")
(set-setting-for! (list "buffer" "*scratch*") "cursorline" "off")
(set-setting-for! (list "pattern" "\\.log$") "line-numbers" "relative")
```

Where several apply to one buffer, a rule for the buffer's name counts first, then one for
a minor mode, then the major mode's, then a pattern's; of two alike, the later. What no
rule says is as `set-setting!` has it. `(unset-setting-for! where "line-numbers")` takes a
rule back.

Only `cursor-shape`, `cursorline`, `cursorline-unfocused` and `line-numbers` can differ.
Fonts and sizes are the same in every window.

## Settings

`(set-setting! "font-size" 16)` changes one, and `(setting "font-size")` reads it.

| Setting | Starts as | Is |
|---|---|---|
| `theme-light`, `theme-dark` | `"vyne-day"`, `"vyne-night"` | The theme for each appearance |
| `font-family` | `""` | The editor font; empty for the platform's monospace font |
| `interface-font-family` | `""` | The font of everything else; empty for the editor font |
| `font-size` | `14` | In pixels |
| `line-height` | `20` | In pixels |
| `font-weight` | `400` | From 100 to 900 |
| `font-style` | `"normal"` | `"normal"` or `"italic"`, for all text |
| `font-fallbacks`, `font-features` | `""` | [Fallback fonts and OpenType features](configuration.md#fonts) |
| `interface-font-size` | `0` | In pixels; 0 for the editor's size |
| `text-rendering` | `""` | `"grayscale"`, `"subpixel"` or the system's choice; [no visible effect on the Mac tried](configuration.md#fonts) |
| `text-scale` | `0` | Steps of a tenth, from -10 to 10 |
| `cursor-shape` | `"block"` | `"block"`, `"bar"` or `"underline"` |
| `cursorline` | `"row"` | What of the [cursor's line](#the-cursors-line) is marked |
| `cursorline-unfocused` | `#f` | Whether windows without the keyboard mark theirs too |
| `line-numbers` | `"absolute"` | [What is shown beside each line](#line-numbers) |
| `window-padding` | `4` | In pixels |
| `which-key`, `which-key-delay` | `#t`, `500` | [What can follow a key](which-key.md) |
| `documentation-at-cursor` | `#t` | [The function being typed](help.md#at-the-cursor) |
| `keep-server-running` | `#f` | [Whether the server outlives its clients](running.md#coming-back) |
| `ligatures` | `#f` | Whether fonts join characters |
| `spacing` | `4` | The unit of space, in pixels |
| `border-width`, `popup-radius` | `1`, `6` | In pixels |
| `status-line-height`, `message-area-height`, `menu-row-height` | `24`, `20`, `22` | In pixels |
| `candidate-rows` | `10` | How many choices a prompt shows at a time, from 1 to 100 |

The window draws with all of these; `popup-radius` rounds the corners of [floating
popups](display-rules.md#popups). In the command-line client only `candidate-rows` has an
effect. Put changes you want to keep in
your [init file](configuration.md). See the [functions](reference/style.md).
