# Themes and settings

Vyne ships two themes of its own, **Vyne Night** (dark) and **Vyne Day** (light), and the
[window](gui.md) follows your system's appearance between them. It also has
[popular open-source themes](#built-in-themes). The command-line client shows text only.

## Your own theme

A theme names faces. Each face is a list: its name, then `"foreground"` or
`"background"` with a colour, [`"weight"`](#weights) with a number,
[`"scale"`](#sizes) with a number, [`"family"`](#families) with a name, and any of `"bold"`,
`"italic"`, `"underline"` and `"strikethrough"`.

```scheme
(define-theme 'midnight 'dark
  (list (list 'bg 'background "#000000")
        (list 'text 'foreground "#e0e0e0")
        (list 'keyword 'foreground "#c99cf0" 'bold)))

(set-setting! 'theme-dark 'midnight)
```

A theme replaces the one of its name as a whole: faces it leaves out are not taken from
another theme. The face names are those of the
[design scheme](https://github.com/ezechukwu69/vyne/blob/main/docs/design/design-scheme.md#colours).

If `theme-light` or `theme-dark` names a theme there is none of, the window says so below
your text and draws with the other of the two. It does the same for a font that is not
installed.

## Built-in themes

Vyne Night and Day are what you see until you choose another. These themes, written again
from popular open-source ones with the original colours, are built in; choose one with
`M-x load-theme`, or `(set-setting! 'theme-dark 'catppuccin-mocha)` in your
[init file](configuration.md). Their authors, sources, versions and licences are in the
[notices](https://github.com/ezechukwu69/vyne/blob/main/docs/theme-notices.md).

| Theme | Names | Appearance |
|---|---|---|
| Catppuccin | `catppuccin-latte`, `catppuccin-frappe`, `catppuccin-macchiato`, `catppuccin-mocha` | Latte light, the rest dark |
| Dracula | `dracula`, `alucard` | Alucard light |
| Everforest | `everforest-dark-hard`, `-medium`, `-soft`, and `everforest-light-hard`, `-medium`, `-soft` | both |
| Gruvbox | `gruvbox-dark`, `gruvbox-light` | both (medium contrast) |
| Kanagawa | `kanagawa-wave`, `kanagawa-dragon`, `kanagawa-lotus` | Lotus light |
| Nord | `nord` | dark only |
| One | `one-dark`, `one-light` | both |
| Rosé Pine | `rose-pine`, `rose-pine-moon`, `rose-pine-dawn` | Dawn light |
| Solarized | `solarized-dark`, `solarized-light` | both |
| Tokyo Night | `tokyo-night`, `tokyo-night-storm`, `tokyo-night-light` | Light light |

Each gives every face Vyne Night gives, terminal colours too. Where an original has no
colour for a face, such as the background of an added line, it is a blend of the theme's
own colours into its background. Their terminal bright colours are the same as the normal ones, and the terminal background colours are a quarter of each terminal colour. One's originals have no terminal colours, so One's are
its own palette's. On a light theme the terminal's black is a readable grey and its white
the text colour, as in Vyne Day. A theme is not changed to meet the design's contrast: the
colours below 4.5 to 1 against the theme's background are listed in the
[contrast of the built-in themes](https://github.com/ezechukwu69/vyne/blob/main/docs/theme-notices.md#contrast).
Gruvbox's repository declares MIT but gives no licence text, which the owner accepted.

## Building on another theme

`derive-theme` makes a theme from one there is, and says only what differs:

```scheme
(derive-theme 'deep 'vyne-night
  (list (list 'bg 'background "#000000")))

(set-setting! 'theme-dark 'deep)
```

A face given here replaces the whole face of that name; the others, and whether the theme
is light or dark, come from the one built on, as it is when `derive-theme` runs.
`(theme-names)` returns the themes there are.

## Trying themes

Press `M-x`, run `load-theme`, and move through the list: the window is drawn in the theme
you are on. `RET` keeps it, for both of your system's appearances; with `C-u M-x`, only
for the appearance the theme is made for. `C-g` goes back to what you had. To keep your
choice for next time, put `set-setting!` in your [init file](configuration.md).

## Adding more themes

Every `define-theme` or `derive-theme` that Vyne runs adds a theme, up to 100 with
Vyne's own. Where you write it decides how long it lasts:

| Written in | There |
|---|---|
| A buffer, evaluated with `C-c C-b` | Until Vyne stops |
| Your [init file](configuration.md#the-init-file) | At every start |
| A file beside the init file that it requires | At every start, a theme or a family to a file |
| A [package](#sharing-themes-as-a-package) | At every start, on each machine that installs it |

For a file of its own, save `midnight.scm` beside the init file and put
`(require "midnight.scm")` in it. Derive from the Vyne theme of the same appearance, so
that a face you leave out still has a colour.

## Sharing themes as a package

A [package](packages.md#writing-a-package) may hold nothing but themes. Put two files at
the top of a Git repository. The first is `vyne-package`:

```text
name plum
api 1
load plum.scm
description Plum, a light and a dark theme.
```

The second is the file it loads, `plum.scm`:

```scheme
;; Plum, by its author's name. State its licence here and add a LICENSE file.
(derive-theme 'plum-night 'vyne-night
  (list (list 'bg 'background "#1d1420")
        (list 'text 'foreground "#e8dcee")
        (list 'keyword 'foreground "#d7a6f0" 'bold)))

(derive-theme 'plum-day 'vyne-day
  (list (list 'bg 'background "#fbf6fd")
        (list 'text 'foreground "#35233d")
        (list 'keyword 'foreground "#7a2f9e" 'bold)))
```

Commit and push. Whoever wants it runs `M-x package-install`, gives `plum` and the
repository's address, then picks a theme with `M-x load-theme`. To keep the choice they
put `(set-setting! 'theme-dark 'plum-night)` in their init file, which runs after the
packages have loaded.

- Offer a light and a dark theme where you can: the window follows the system between
  `theme-light` and `theme-dark`.
- Begin each theme's name with the package's. Vyne does not check it, and of two themes
  of one name the last defined wins.
- Write the themes in the file `load` names. A function of your own at its top level
  must begin with `plum-` or `%plum-`.
- One wrong face or colour stops the whole package from loading. Evaluate the file with
  `C-c C-b` before you commit it.
- To publish a Zed theme family, [import it](#importing-a-theme-from-zed) and put what is
  written in the file `load` names.
- Colours taken from someone's theme are theirs: publish them only if its licence
  allows it, and keep its notice and authors' names.
- A theme is redefined as soon as the package is updated. Disabling or removing the
  package leaves its themes until Vyne restarts.

## Importing a theme from Zed

Open the theme's `.json` file, press `M-x` and run `import-zed-theme`. A buffer called
`*zed-theme*` shows Scheme that defines a theme for each theme in the file. Nothing is
changed yet:

1. Read it, and change what you like.
2. `C-c C-b` evaluates it; `M-x load-theme` then offers the themes.
3. To keep them, save it with `C-x C-w` and put its text in your
   [init file](configuration.md#the-init-file).

The top of the buffer names the family, its author and, if the file says it, its licence.
Zed keeps a theme's licence in a file beside it: keep that notice and the author's name
with a theme you pass on. Vyne comes with no imported theme.

Under each theme, comments say what was not carried over: the faces the file gave no
colour, which are as in `vyne-day` or `vyne-night`, and the file's settings that no face
takes. A colour that is partly transparent is mixed with the editor's background. Italic
and weights of syntax are kept.

Each face takes the first of these names that the file gives a colour. `syntax.` names
are under the theme's `syntax`, and `players.` ones under its first player.

| Face | Attribute | Zed's names |
|---|---|---|
| `bg` | background | `editor.background` |
| `surface` | background | `surface.background` |
| `raised` | background | `elevated_surface.background` |
| `current-line` | background | `editor.active_line.background` |
| `selection` | background | `players.selection` |
| `menu` | background | `elevated_surface.background` |
| `menu-selected` | background | `element.selected` |
| `cursor` | background | `players.cursor` |
| `border` | foreground | `border` |
| `text` | foreground | `editor.foreground`, `text` |
| `muted` | foreground | `text.muted` |
| `subtle` | foreground | `editor.line_number`, `text.placeholder` |
| `accent` | foreground | `text.accent` |
| `prompt` | foreground | `text.accent` |
| `key` | foreground | `text.accent` |
| `error` | foreground | `error` |
| `warning` | foreground | `warning` |
| `info` | foreground | `info` |
| `success` | foreground | `success` |
| `keyword` | foreground | `syntax.keyword` |
| `function` | foreground | `syntax.function` |
| `type` | foreground | `syntax.type` |
| `string` | foreground | `syntax.string` |
| `number` | foreground | `syntax.number` |
| `comment` | foreground | `syntax.comment` |
| `link` | foreground | `syntax.link_uri` |
| `diff-heading` | background | `surface.background` |
| `symbol-highlight` | background | `editor.document_highlight.read_background` |
| `diff-added` | background | `created.background` |
| `diff-removed` | background | `deleted.background` |
| `diff-added-word` | background | `version_control.word_added` |
| `diff-removed-word` | background | `version_control.word_deleted` |
| `merge-ours` | background | `version_control.conflict_marker.ours` |
| `merge-theirs` | background | `version_control.conflict_marker.theirs` |
| `isearch` | background | `search.active_match_background` |
| `lazy-highlight` | background | `search.match_background` |

The terminal colours are kept as faces too, `terminal-background`,
`terminal-foreground`, and `terminal-black` to `terminal-white` with their
`terminal-bright-` forms, from Zed's `terminal.` names. The [output of a
compilation](processes.md) is drawn in `terminal-black` to `terminal-white` and their
bright forms, with `terminal-bold` for bold, and colours behind text in
`terminal-on-black` to `terminal-on-white`. The built-in themes give all of these; a
theme imported from Zed gives no `terminal-on-` faces, so those are drawn in nothing.

## The status, tab and workspace lines

The themes that come with Vyne give the status line's [nano style](status-line.md) its
badge, `status-badge`, `status-badge-modified` and `status-badge-read-only`, and the
`status-name` and `status-branch` of its buffer and branch. They give the lines no other
faces of their own; yours or `set-face!` can. See [the status line](status-line.md#colours-and-hiding), [tabs](tabs.md#colours)
and [workspaces](workspaces.md#how-the-bar-looks) for their names.

## One face of your own

To change a face without writing a theme:

```scheme
(set-face! 'current-line 'background "#202830")
```

It then looks so in every theme, light and dark, including those declared afterwards; the
attributes are those of `define-theme`. `(set-face! 'current-line)`, with none, gives
the face back to the themes.

To colour the text a pattern matches, see [colouring text](font-lock.md). To colour
the parts a grammar finds more finely than these faces do, give a face a name beginning
`syntax.`: see [syntax colours](syntax.md#colours).

## Markdown

Where Markdown is shown formatted, as [what a language server
says](language-servers.md#what-is-at-the-cursor) is, headings are drawn in
`markdown-heading`, strong text in `markdown-strong` and emphasised text in
`markdown-emphasis`: bold, bold and italic in a theme that gives them no look. Code within
a line is in `string`, links in `link`, rules and quotations in `comment`, and blocks of
code in the faces of their language. To read a file of your own so, see [reading
Markdown](editing.md#reading-markdown).

## The outline of popups

The list and the text drawn beside the cursor, such as completions and a signature, have
an outline in the colour of the face `subtle`, which line numbers are drawn in, or of the
face `popup-border` where a theme or you give it one. For a colour of your own in every
theme:

`(set-face! 'popup-border 'foreground "#6ee7a8")`

Its width is the setting `border-width`, at least one pixel, and `popup-radius` rounds
its corners.

## The cursor's line

The line the cursor is on is drawn in the face `current-line`. Choose how much of it, in
your init file or [while Vyne runs](live.md):

```scheme
(set-setting! 'cursorline 'number)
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
(set-face! 'keyword 'foreground "#c99cf0" 'weight "600")
```

`"bold"` instead means heavier than `font-weight`, whatever that is. A face that says
both goes by its weight. How many weights look different depends on the font: Menlo,
the font on a Mac unless you choose another, has only regular and bold.

## Families

A face can name a font family of its own, for proportional text in prose or headings:

```scheme
(set-face! 'syntax.title.markup.h1 'bold 'scale "1.4" 'family "Helvetica")
```

Only the window of the app draws it, in the text of buffers; the terminal ignores it, and
popups, the status line and plugin panels keep their own fonts. A family that is not
installed is drawn in the editor's font. The window measures each family and tells the
server how wide its characters are, and wrapping, `next-line` and `previous-line`,
paging, `gj`, `gk`, the cursor, selections and mouse clicks go by those widths. Lines are
no taller for another family: give the face a [size](#sizes) for that.

What counts characters counts them in any family: rectangles, tab stops, Evil's `|`,
block selection and the columns Evil keeps. Characters are measured one at a time, so
rows are parted without kerning or ligatures; characters outside ASCII are taken to be
as wide as the widest measured, so such rows part early; and where light and dark themes
give a face different families, the server goes by one of them.

## Sizes

A face can have a size relative to `font-size`, written as text from `"1.0"` to `"3.0"`:

```scheme
(define-face 'big-heading 'bold 'scale "1.4")
```

The window draws text in such a face that much larger, and a line is as tall as its
largest face, so lines differ in height. Wrapping goes by the width of each stretch of a
line, so a large word in a line takes no more room than it is drawn in.
Line numbers, signs and notes stay at the editor's size. Only the window of the app
does this: the terminal ignores a scale. The status screen of `vc` uses it for its
section headings, and the default theme makes the `#` and `##` headings of a Markdown file
1.4 and 1.2 times larger, in the faces `syntax.title.markup.h1` and `.h2`. Markdown shown
formatted (`*documentation*`, `markdown-preview`) does the same in `markdown-h1` and
`markdown-h2`, the section lines of `*help*` such as `Commands:` are 1.2 times larger in
`help-heading`, and the start screen's title is in `vc-title`. A plugin surface draws a
`text` in a scaled face at that size too; give it `'rows` for the room it needs. A cursor at the
end of a line, line breaks, indent guides, whitespace marks and text being composed by an
input method are drawn by the size of the text they are at. Faces from syntax, from
language servers and from decorations count, as those of font lock do, when the cursor is
kept in sight. `next-line` and `previous-line` keep to the same place across the window,
not the same number of characters; paging counts the lines' heights; and Evil's `gj` and
`gk` go by the rows as they are drawn.

Some things count characters whatever size they are drawn at, as in Emacs with a font of
varying widths: rectangles, tab stops, Evil's `|` and block selection, the column Evil's
`j` and `k` keep, and how far along its row `gj` and `gk` keep. Moving more than a few
windows' height in one command (a count of more than 1,000 lines, or `gj` past the rows
about the cursor) goes by the editor's size for what is further off.

## Line numbers

`(set-setting! 'line-numbers 'relative)` shows beside each line how far it is from the
cursor's, which keeps its own number: the figure to give `C-u` before moving up or down
that far. `"off"` shows none and keeps no room for them, and `"absolute"`, the start,
numbers every line. It can [differ by mode or buffer](#settings-for-some-buffers).

## The margin

Left of the line numbers is a margin for signs, such as those of
[diagnostics](language-servers.md). `(set-setting! 'margin-width 4)` makes it four
columns wide, from 0 to 16; it starts at 2. It is never narrower than the widest of the
signs set and a column after it, so `0` makes it as narrow as the signs allow, and with
every sign set to `""` it takes no room at all. It is the same in every window. The
command-line client draws no margin.

## Scrolling

A window scrolls as little as keeps the cursor in view. `(set-setting! 'scroll-margin 3)`
makes it keep three lines above and below the cursor too, where the text has them. It
keeps at most half its height on each side, so a large number holds the cursor in the
middle. The mouse wheel and `C-l` put the window where you ask; the next command that
moves the cursor, or changes text, brings the margin back.

The window scrolls smoothly. A trackpad moves the text by the pixel; each step of a mouse
wheel eases in over about a tenth of a second, and a step during one goes on from where it
has come to. A jump of the window that a command makes, such as `C-v`, `M-v`, `C-l`, a
search or going to a line, slides the old text out and the new text in over the same time,
and the cursor, selections and clicks go by where the text is drawn. `(set-setting!
'smooth-scrolling #f)` goes back to moving a whole line at a time and jumping at once. The
window also does so where the system asks to reduce motion. Terminals scroll by rows, and
the command-line client by lines.

## Long lines

A line wider than its window runs off its edge, and the window follows the cursor
sideways. With wrapping, it goes on to further rows instead:

```scheme
(set-setting! 'wrap #t)                              ; everywhere
(set-setting-for! (list 'mode 'text-mode) 'wrap #t)  ; or in some buffers
```

- A row ends after its last space or tab, or where it is full if it has none. A line is
  numbered at its first row.
- `C-v`, `M-v`, `C-l`, the wheel and `scroll-margin` count rows.
- `C-n`, `C-p` and a repeated count such as `C-u 5 C-n` move by whole lines, not rows.
- The rows after the first start where the line's text does: after its indentation, and
  after the marker of a list item (`- `, `* `, `+ `, `1. `, `1) `) or the comment string of
  the mode (`// `), so that the text stays in a column. At most half the window's width is
  kept, and `(set-setting! 'wrap-keeps-indent #f)` turns it off, everywhere or by mode or
  buffer. Moving by rows counts characters, so the blanks kept are no part of a column.
- A line over 100,000 bytes is not wrapped.
- The command-line client does not wrap. Characters drawn wider than expected, such as
  some symbols, can make a row run past the edge until the cursor is on them.
- A [scrollbar](gui.md#scrollbars-dividers-and-prompts) measures lines, so it is
  approximate where lines are long.

## Blanks and indentation

`(set-setting! 'show-whitespace #t)` puts a dot on each space and a short line on each
tab, in the colour of the face `subtle`.

`(set-setting! 'indent-guides 4)` draws a line through indentation every four columns, in
the colour of the face `border`. Empty lines have none. 0, the start, draws none.

In the window with the keyboard, the line beside the block that holds the cursor, or that
the cursor's line opens or closes, is drawn in the colour of the `subtle` face, so that
it stands out.

`M-x toggle-indent-guides` draws them in this buffer only, or stops. Turned on again, they
are as far apart as they were; the first time, as the setting says, or one step of the
buffer's indentation apart if that is 0.

Both, and `cursor-blink`, can [differ by mode or buffer](#settings-for-some-buffers):

```scheme
(set-setting-for! (list 'mode 'scheme-mode) 'indent-guides 2)
```

## Settings for some buffers

`set-setting-for!` gives a setting another value in the buffers you say:

```scheme
(set-setting-for! (list 'mode 'help-mode) 'line-numbers 'off)
(set-setting-for! (list 'buffer "*scratch*") 'cursorline 'off)
(set-setting-for! (list 'pattern "\\.log$") 'line-numbers 'relative)
```

A rule can also be for the files in a directory or below it, as
`(list 'under "/home/ada/work")`; [projects](projects.md#settings-of-a-project) use
these. Where several apply to one buffer, a rule for the buffer's name counts first, then
one for a directory (the deepest first), then one for
a minor mode, then the major mode's, then a pattern's; of two alike, the later. For
`grammar`, a pattern counts before either mode's. What no
rule says is as `set-setting!` has it. `(unset-setting-for! where 'line-numbers)` takes a
rule back.

Of Vyne's settings, only `comment-string`, `cursor-blink`, `cursor-shape`, `cursorline`,
`cursorline-unfocused`, `documentation-at-cursor`, `grammar`, `indent-guides`,
`indent-unit`, `language-servers`, `line-numbers`, `scroll-margin`, `show-whitespace` and
`wrap` can differ. Fonts and sizes are the same in
every window. A setting you define yourself can differ too: a command reads its value in
its own buffer with `buffer-setting`.

```scheme
(define-setting 'indent 4)
(set-setting-for! (list 'mode 'scheme-mode) 'indent 2)
;; In a command: (buffer-setting cx 'indent)
```

## Settings

`(set-setting! 'font-size 16)` changes one, and `(setting 'font-size)` reads it. A value a
setting does not take, such as `(set-setting! 'font-size 200)` or `(set-setting!
'cursor-shape 'beam)`, is an error that says what it takes, and changes nothing. In the
[init file](configuration.md#the-init-file) it does not stop the file: the rest loads,
and the message area then says which values were refused. A value of the wrong kind,
such as text for a number, stops the file as any error does.

| Setting | Starts as | Is |
|---|---|---|
| `theme-light`, `theme-dark` | `"vyne-day"`, `"vyne-night"` | The theme for each appearance |
| `font-family` | `""` | The editor font; empty for the platform's monospace font |
| `interface-font-family` | `""` | The font of everything else; empty for the editor font |
| `font-size` | `14` | In pixels |
| `line-height` | `24` | In pixels |
| `font-weight` | `400` | From 100 to 900 |
| `font-style` | `"normal"` | `"normal"` or `"italic"`, for all text |
| `font-fallbacks`, `font-features` | `""` | [Fallback fonts and OpenType features](configuration.md#fonts) |
| `interface-font-size` | `0` | In pixels; 0 for the editor's size |
| `text-rendering` | `"system"` | `"grayscale"`, `"subpixel"` or the system's choice; [no visible effect on the Mac tried](configuration.md#fonts) |
| `text-scale` | `0` | Steps of a tenth, from -10 to 10 |
| `cursor-shape` | `"block"` | `"block"`, `"bar"` or `"underline"` |
| `cursorline` | `"row"` | What of the [cursor's line](#the-cursors-line) is marked |
| `cursorline-unfocused` | `#f` | Whether windows without the keyboard mark theirs too |
| `line-numbers` | `"absolute"` | [What is shown beside each line](#line-numbers) |
| `cursor-blink` | `#f` | Whether the cursor blinks; it holds still as you type |
| `show-whitespace`, `indent-guides` | `#f`, `0` | [Blanks and indentation](#blanks-and-indentation) |
| `scroll-margin` | `0` | [Lines kept around the cursor](#scrolling) |
| `wrap` | `#f` | Whether [long lines](#long-lines) go on to further rows |
| `wrap-keeps-indent` | `#t` | Whether those rows [start at the line's indentation](#long-lines) |
| `window-padding` | `4` | In pixels |
| `margin-width` | `2` | [Columns for signs](#the-margin), left of the line numbers |
| `title-bar`, `window-opacity`, `window-blur` | `#t`, `100`, `#f` | [How the window looks](gui.md#how-the-window-looks) |
| `scrollbar`, `prompt-position` | `#f`, `'bottom` | [Scrollbars, dividers and where prompts are](gui.md#scrollbars-dividers-and-prompts) |
| `window-width`, `window-height` | `0`, `0` | The size it opens at |
| `which-key`, `which-key-delay` | `#t`, `500` | [What can follow a key](which-key.md) |
| `documentation-at-cursor` | `#t` | [What is said of the cursor](help.md#at-the-cursor) |
| `clipboard` | `#t` | Whether killing and yanking [reach the system's clipboard](killing.md#the-systems-clipboard) |
| `keep-server-running` | `#f` | [Whether the server outlives its clients](running.md#coming-back) |
| `directory-view`, `explorer-follow` | `"dired"`, `#t` | [The explorer](explorer.md) |
| `ligatures` | `#f` | Whether fonts join characters |
| `spacing` | `4` | The unit of space, in pixels |
| `border-width`, `popup-radius` | `1`, `10` | In pixels |
| `status-line-height`, `message-area-height`, `menu-row-height` | `32`, `30`, `28` | In pixels |
| `candidate-rows` | `10` | How many choices a prompt shows at a time, from 1 to 100 |

With `message-area-height` at 0 the message area takes no room: a message lies over the
last line while there is one. `status-line`, `tab-line`, `workspace-line`, `title-bar`,
`scrollbar` and `which-key` show or hide the other parts, and each window's
[tab line](tabs.md), with [segments](status-line.md) of your own, serves as its header
line.

The window draws with all of these; `popup-radius` rounds the corners of [floating
popups](display-rules.md#popups). In the command-line client only `candidate-rows` has an
effect. Put changes you want to keep in
your [init file](configuration.md). See the [functions](reference/style.md).
