# Vim's keys: Evil

Evil gives Vyne Vim's way of editing. Emacs's keys are the other choice, and you can go
from one to the other while Vyne runs.

## Turning it on and off

`M-x evil-mode` turns Evil on in every buffer, or off again. To start with it on, put
this in your [init file](configuration.md#the-init-file):

```scheme
(set-setting! 'evil #t)
```

Setting `evil` while Vyne runs takes effect in each buffer as you next come to it;
`evil-mode` takes effect at once. Either way it is one choice for the whole editor.

## States

The status line names the state a buffer is in.

| State | What keys do | Reached by |
|---|---|---|
| Normal | Move and change the text. Nothing is typed. | `ESC` |
| Insert | Type, and run Vyne's own keys. | `i a I A o O s S c C` |
| Visual | Motions select; an operator takes the selection. | `v V` |
| Operator | Wait for what an operator is to work on. | `d c y > < gu gU g~` |
| Motion | Move in a directory listing, help or a list of changes. | Opening one |
| Emacs | Everything is as with Evil off. | `C-z`, and again to go back |

The cursor is a bar in insert state and a block in the others.

Keys Evil does not use keep their usual meaning, so `C-x C-s`, `C-x C-f`, `C-x b`,
`M-x` and `C-h` work in every state. Prompts, searching and menus use their usual keys.

## Motions

A number before a motion repeats it: `3w`, `10j`.

| Keys | To |
|---|---|
| `h` `l` | Left and right, within the line |
| `j` `k` | Down and up, keeping the column |
| `w` `b` `e` `ge` | Words: next start, start, end, end before. `W B E gE` part words at blanks only |
| `0` `^` `$` | The line's start, first character that is not blank, last character |
| `RET` | The next line's first character that is not blank |
| `gg` `G` | The first and last lines, or the line of a number given first |
| `{` `}` | The empty line before or after a paragraph |
| `%` | The bracket that matches the next one on the line |
| `f` `t` `F` `T` | A character on the line, or just short of it; `;` and `,` again |
| `/` `?` | Search for a regular expression, onward or back; `n` and `N` again |
| `*` `#` | The word at the cursor, onward or back |
| `C-d` `C-u` | Half a window down or up |

Searches go round at the end of the buffer. Patterns are Vyne's
[regular expressions](search.md), not Vim's.

## Operators

| Keys | Does |
|---|---|
| `d` | Delete |
| `c` | Delete and type in its place |
| `y` | Copy |
| `>` `<` | Indent a step, or take a step away |
| `gu` `gU` `g~` | Small letters, capitals, the other case |

An operator takes what the motion or text object after it covers: `dw`, `c$`, `y3j`,
`>ip`. Pressed twice it takes lines: `dd`, `cc`, `yy`, `>>`, `<<`, `guu`, `gUU`,
`g~~`. Numbers before the operator and before the motion multiply: `2d3w` deletes six
words. As in Vim, `cw` stops at the end of the word, and `dw` on a line's last word
leaves the line break. A key an operator cannot take gives it up, and so do `ESC` and
`C-g`. After `g`, or while the key after `f`, `t`, `i` or `a` is awaited, give it up
with `ESC`.

## Other changes

| Keys | Does |
|---|---|
| `x` `X` | Delete the character at the cursor, or before it |
| `r` | Put the next character typed in its place |
| `~` | Change its case and move on |
| `s` `S` | Replace the character, or the line, and type |
| `D` `C` `Y` | Delete or change to the line's end; copy the line |
| `J` | Join the next line onto this one |
| `p` `P` | Paste after or before the cursor |
| `.` | Make the last change again; a number first replaces its number |
| `u` `C-r` | Undo and redo. A change and what you typed for it undo as one step |
| `zz` | Scroll the cursor's line to the middle |
| `:` | Run a command by name |

## Text objects

After an operator, or in visual state, `i` takes the inside of something and `a` all of
it.

| After `i` or `a` | Takes |
|---|---|
| `w` `W` | A word |
| `"` `'` `` ` `` | Quoted text on the line |
| `(` `)` `b` | Round brackets |
| `[` `]` | Square brackets |
| `{` `}` `B` | Braces |
| `<` `>` | Angle brackets |
| `p` | A paragraph |
| `f` `c` | A function or a class, in a buffer with a [grammar](syntax.md) |

Brackets are matched as they stand in the text, those in strings and comments among
them.

## Visual state

`v` selects characters and `V` whole lines. Motions and text objects move the end of the
selection, `o` goes to its other end, and `d c y > < u U ~ x s p` and `gu gU g~` work on
it. `ESC`, or the same `v` or `V` again, leaves.

## Registers

`"` and a name before a delete, copy or paste uses that register: `"ayy`, `"ap`. A
capital adds to the register, and `"_` throws the text away. Every delete and copy also
goes on the [kill ring](killing.md), which is what you paste with no register named,
and with `"+`, `"*` or `""`. So `p` pastes what Emacs's keys killed, and the system
clipboard follows the clipboard setting.

## Macros

`q` and a name starts recording what you type, and `q` stops. `@` and the name plays it,
`@@` plays the last again, and a number first plays it so often. Macros are kept apart
from the text registers. Recording and `.` hold up to 2048 keys.

## Listings and help

In a directory listing, help and a list of a language server's changes, `j`, `k`, `gg`,
`G`, `C-d`, `C-u`, `/`, `?`, `0`, numbers and `:` are Vim's, `gr` reads a directory
again, and every other key does what it does there with Evil off: in help, `l` goes
back. The [explorer](explorer.md) keeps all of its own keys, which are Vim's already.
Editing a listing's names (`C-x C-q`) gives normal state.

## What is not there

Marks, `H` `M` `L`, selecting a block (`C-v`), replace state (`R`), command-line commands
such as `:w` (use `C-x C-s`), and numbers before `i`, `a` and `o`. A change made to a
visual selection is not repeated by `.`. With `V`, the cursor is drawn at the end of its
line. `J` with a number leaves the cursor where the
first lines joined. More than one character pasted, or composed by an input
method, goes into the buffer even in normal state; a single one counts as its key. Registers, macros and the last change are
shared by everyone attached to one Vyne.

[Every command and its keys](keys.md#evil).
