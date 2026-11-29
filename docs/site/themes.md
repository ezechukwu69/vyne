# Themes and settings

Vyne ships two themes, **Vyne Night** (dark) and **Vyne Day** (light), and the
[window](gui.md) follows your system's appearance between them. The command-line client
shows text only.

## Your own theme

A theme names faces. Each face is a list: its name, then `"foreground"` or
`"background"` with a colour, and any of `"bold"`, `"italic"` and `"underline"`.

```scheme
(define-theme "midnight" "dark"
  (list (list "bg" "background" "#000000")
        (list "text" "foreground" "#e0e0e0")
        (list "keyword" "foreground" "#c99cf0" "bold")))

(set-setting! "theme-dark" "midnight")
```

A theme replaces the one of its name as a whole: faces it leaves out are not taken from
another theme. The face names are those of the
[design scheme](../design/design-scheme.md#colours).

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
| `font-fallbacks`, `font-features` | `""` | [Fallback fonts and OpenType features](configuration.md#fonts) |
| `interface-font-size` | `0` | In pixels; 0 for the editor's size |
| `text-rendering` | `""` | `"grayscale"`, `"subpixel"` or the system's choice |
| `text-scale` | `0` | Steps of a tenth, from -10 to 10 |
| `cursor-shape` | `"block"` | `"block"`, `"bar"` or `"underline"` |
| `window-padding` | `4` | In pixels |
| `which-key`, `which-key-delay` | `#t`, `500` | [What can follow a key](which-key.md) |
| `documentation-at-cursor` | `#t` | [The function being typed](help.md#at-the-cursor) |
| `keep-server-running` | `#f` | [Whether the server outlives its clients](running.md#coming-back) |
| `ligatures` | `#f` | Whether fonts join characters |
| `spacing` | `4` | The unit of space, in pixels |
| `border-width`, `popup-radius` | `1`, `6` | In pixels |
| `status-line-height`, `message-area-height`, `menu-row-height` | `24`, `20`, `22` | In pixels |
| `candidate-rows` | `10` | How many choices a prompt shows at a time, from 1 to 100 |

The window draws with all of these but `popup-radius`, having no popups. In the
command-line client only `candidate-rows` has an effect. Put changes you want to keep in
your [init file](configuration.md). See the [functions](reference/style.md).
