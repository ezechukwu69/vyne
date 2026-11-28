# Themes and settings

Vyne ships two themes, **Vyne Night** (dark) and **Vyne Day** (light), and a graphical
client is to follow your system's appearance between them. No client draws colours yet:
the command-line client shows text only.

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
| `ligatures` | `#f` | Whether fonts join characters |
| `spacing` | `4` | The unit of space, in pixels |
| `border-width`, `popup-radius` | `1`, `6` | In pixels |
| `status-line-height`, `message-area-height`, `menu-row-height` | `24`, `20`, `22` | In pixels |
| `candidate-rows` | `10` | How many choices a prompt shows at a time, from 1 to 100 |

Only `candidate-rows` has an effect you can see today. There is no init file yet, so a
change lasts as long as the server runs. See the [functions](reference/style.md).
