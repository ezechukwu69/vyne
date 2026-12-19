# Vim's keys: Evil

Evil gives Vyne Vim's way of editing, with most of the keys Neovim has by default
([what is not there](#what-is-not-there-or-differs)). Emacs's keys are the other choice,
and you can go from one to the other while Vyne runs.

## Turning it on and off

Evil comes with Vyne as a [package](packages.md). `M-x package-disable` leaves it out
altogether, at once; as it is, it is there and off.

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
| Visual | Motions select; an operator takes the selection. | `v V C-v` |
| Operator | Wait for what an operator is to work on. | `d c y > < = ! gu gU g~ g? gc gq gw` |
| Replace | Type over the text. | `R` |
| Motion | Move in a directory listing, help or a list of changes. | Opening one |
| Emacs | Everything is as with Evil off. | `C-z`, and again to go back |

The cursor is a bar in insert state and a block in the others.

Keys Evil does not use keep their usual meaning, so `C-x C-s`, `C-x C-f`, `C-x b`,
`C-c`, `M-x` and `C-h` work in normal, visual and motion state. In insert state `C-h`,
`C-w`, `C-u` and a few more are Vim's ([below](#insert-and-replace-state)). Prompts,
searching and menus use their usual keys.

## Motions

A number before a motion repeats it: `3w`, `10j`.

| Keys | To |
|---|---|
| `h` `l`, arrows | Left and right, within the line |
| `j` `k`, arrows, `C-n` `C-p` | Down and up, keeping the column |
| `w` `b` `e` `ge` | Words: next start, start, end, end before. `W B E gE` part words at blanks only |
| `0` `^` `$` `g_` | The line's start, first and last characters that are not blank, last character |
| `\|` | The column of a number |
| `RET` `+` `-` `_` | The first character that is not blank, of the next line, the one before, or this one |
| `gg` `G` | The first and last lines, or the line of a number given first |
| `H` `M` `L` | The top, middle and bottom lines the window shows |
| `(` `)` `{` `}` | The sentence or paragraph before or after |
| `[[` `]]` `[]` `][` | A line that starts with `{` or `}` |
| `[(` `[{` `])` `]}` | The bracket that holds the cursor |
| `[n` `]n` | The marker line of a merge conflict before or after (`<<<<<<<`, `=======`, `>>>>>>>`, or the line of seven bars before the base); with none, the cursor stays |
| `%` | The bracket that matches the next one on the line; with a number, that percentage of the buffer |
| `f` `t` `F` `T` | A character on the line, or just short of it; `;` and `,` again |
| `/` `?` | Search for a regular expression, onward or back; `n` and `N` again |
| `*` `#` `g*` `g#` | The word at the cursor, as a whole word or within others |
| `gj` `gk` | Down and up by rows of a wrapped line |
| `gn` `gN` | Select the match of the last search at or after the cursor, or before it; after an operator, take it, so that `cgn` and then `.` change one match after another |
| `C-d` `C-u` `C-f` `C-b` | Half a window, or a window, down or up |

Searches go round at the end of the buffer. Patterns are Vyne's
[regular expressions](search.md), not Vim's. While one is typed at `/` or `?`, the prompt
shows how many matches there are and which of them `RET` goes to, as `2/5`.

### Marks and jumps

`m` and a name marks the cursor's place. `'` and the name goes to its line, and `` ` ``
to the very place; both work after an operator. A capital mark is remembered with its
file, from one run of Vyne to the next, so that `'A` opens the file again; it moves
with your edits and is kept as it then is whenever you save. In a later run it is
[found by the text about it](bookmarks.md#finding-the-place-again). Opening a file for a mark
goes to the very place, and does not work after an operator. `''` goes back to where the cursor jumped from. `C-o` goes back through the
places jumps left, and `C-i` (or `TAB`) on again. `<` and `>` are the ends of what was
selected last, and `gi` types again where typing last ended. `g;` goes to where the
buffer was changed before, up to 50 changes back, and `g,` on again.

### Scrolling

`C-e` and `C-y` scroll a line. `zt` `zz` `zb` put the cursor's line at the top, middle
or bottom of the window; `z RET`, `z.` and `z-` do so and go to its first character.

## Operators

| Keys | Does |
|---|---|
| `d` | Delete |
| `c` | Delete and type in its place |
| `y` | Copy |
| `>` `<` | Indent a step, or take a step away |
| `gu` `gU` `g~` | Small letters, capitals, the other case |
| `gc` | Comment the lines out, or take the comment away |
| `g?` | Turn each letter thirteen places on (ROT13) |
| `=` | Indent the lines as the [grammar](syntax.md) says; a buffer without indentation rules is left as it is |
| `gq` `gw` | Fill paragraphs to the column the setting [`fill-column`](editing.md#filling-paragraphs) says; `gw` leaves the cursor where it was. Comment marks and the indentation of lists are kept |
| `!` | [Put what a command prints](#lines-through-commands) in place of the lines |

An operator takes what the motion or text object after it covers: `dw`, `c$`, `y3j`,
`>ip`, `gcap`. Pressed twice it takes lines: `dd`, `cc`, `yy`, `>>`, `<<`, `guu`,
`gUU`, `g~~`, `gcc`, `g??`, `==`, `gqq`, `gww`, `!!`. Numbers before the operator and before the motion multiply: `2d3w`
deletes six words. As in Vim, `cw` stops at the end of the word, and `dw` on a line's
last word leaves the line break. A key an operator cannot take gives it up, and so do
`ESC` and `C-g`. After `g`, `[` or `]`, or while the key after `f`, `t`, `i` or `a` is
awaited, give it up with `ESC`.

## Other changes

| Keys | Does |
|---|---|
| `x` `X` | Delete the character at the cursor, or before it |
| `r` | Put the next character typed in its place |
| `R` | Type over the text; `DEL` puts back what was typed over |
| `~` | Change its case and move on |
| `s` `S` | Replace the character, or the line, and type |
| `D` `C` `Y` | Delete, change or copy to the line's end |
| `J` `gJ` | Join the next line onto this one, with a space or as it is |
| `p` `P` `gp` `gP` | Paste after or before the cursor; with `g`, end up after the text |
| `C-a` | Add one, or the number given first, to the number at or after the cursor |
| `[ SPC` `] SPC` | An empty line above or below |
| `&` `g&` | Make the last `:s` again on this line, or on every line |
| `.` | Make the last change again; a number first replaces its number |
| `u` `C-r` | Undo and redo. A change and what you typed for it undo as one step |
| `g-` `g+` | Go to the [state of the text](editing.md#text-you-typed-over) made before this one, or after, even what was undone and typed over; a number first goes so many. `:undolist` lists them |
| `U` | Put the line changed last back as it was; again undoes that |

A number before `i` `a` `I` `A` types what you type that many times, and before `o` `O`
as that many lines.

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
| `s` `p` | A sentence or a paragraph |
| `t` | An HTML or XML element: what is between its tags, or the tags too |
| `n` | The part of the syntax around the cursor; again for the one around that |
| `f` `c` | A function or a class |

The last three need a buffer with a [grammar](syntax.md). Brackets are matched as they
stand in the text, those in strings and comments among them.

## Visual state

`v` selects characters and `V` whole lines. Motions and text objects move the end of the
selection, and `o` or `O` goes to its other end. `d c y > < u U ~ x s p J gJ gc` and
`gu gU g~` work on it; `r` puts one character in place of each; `C` `S` `R` change its
lines, `X` `D` delete them and `Y` copies them; `*` and `#` search for it. `gv` selects
the same again. `ESC`, or the same `v` or `V` again, leaves. `@` and a name types a
[macro](#macros) on each selected line.

### Blocks

`C-v` selects a block of columns, with a cursor on each line that reaches into it. `o`
goes to the opposite corner and `O` to the other corner on the cursor's line. `d` `x`
delete the block, `y` copies it, and `c` `s` delete it and type on all its lines at
once; `I` and `A` type before or after it on all of them. `r`, `u`, `U`, `~` and `g?`
change what is in it. `p` pastes a copied block as a block, and over a selected block
puts a copied line in each of its lines. `>` `<` `=` `gc` `gq` `!` `J` `C` `D` and the
like work on the whole lines.

A line shorter than the block's left edge is passed over. What `A` types goes at the end
of a line that ends inside the block. Columns count characters, so tabs and wide
characters put a block out of line on screen. There is no block to the lines' ends
(`$`).

## Several cursors

`M-n` `M-p` `M-'` `C-x c a` `C-x c r` `C-M-n` `C-M-p` `C-x c l` and Alt-click make
[several cursors](editing.md#several-cursors) in every state. Those that select matches
go to visual state, so `M-n M-n c` and the new name changes three places. With several
selections `I` and `A` type before or after each.

Motions, operators, text objects, `x r ~ J p P s S C D Y o O v V`, the insert commands,
`.` and macros act at every cursor, as one change. Each cursor keeps its own part of what
a register holds, and pastes it if as many cursors paste; otherwise all the parts are
pasted, a line each.

`ESC` in insert or visual state keeps the cursors, and in normal state leaves the main
one. `R`, `:`, `/` and jumps to a mark or a line work at the main one, or leave one
cursor, and so does typing on the lines of a [block](#blocks) once it is over.

## Insert and replace state

| Keys | Does |
|---|---|
| `ESC` `C-[` | Back to normal state |
| `C-h` `C-w` `C-u` | Delete the character, word, or line before the cursor |
| `C-t` `C-d` | Indent the line a step, or take one away |
| `C-r` and a name | Type what a register holds |
| `C-y` `C-e` | Type the character above or below |
| `C-j` | A new line |
| `C-n` `C-p` | Offer [completions](completion.md) |
| `C-s` | Show the signature of the function being called |
| `C-a` | Type what was typed last |
| `C-o` | Give normal state one command, then type again |

## The command line

`:` opens a command line, which offers what you may mean as you type. `TAB` writes the
offered line, `C-n` and `C-p` choose another, `<up>` and `<down>` go through lines run
before, and `RET` runs what is chosen. What you typed is chosen first whenever it can be
run. `ESC` leaves, and so does `DEL` on an empty line.

A number goes to that line. Before a command, a range says which lines it is for: `%`
every line, `3,7`, `.,$`, `'a,'b`, `.,+2`. Selecting lines and pressing `:` gives
`:'<,'>`.

| Command | Short | Does |
|---|---|---|
| `:write [file]` | `:w` | Save, or write to a file and edit that one from then on |
| `:update` `:saveas file` | `:up` `:sav` | Save if changed; write to another file |
| `:wall` | `:wa` | Save every changed file |
| `:undolist` | `:undol` | List the [states of the text](editing.md#text-you-typed-over), to go to one |
| `:earlier 3` | `:ea` | Go back so many states, or so long: `:earlier 10s`, `5m`, `2h`, `1d` |
| `:later 3` | `:lat` | Go on so many states, or so long |
| `:quit` | `:q` | Close the window, or leave from the last one, [asking about unsaved files](running.md) |
| `:wq` `:xit` | `:x` | Save and close; `:x` saves only if changed |
| `:qall` `:wqall` `:xall` | `:qa` `:wqa` `:xa` | Leave, saving first with the last two |
| `:edit [file]` | `:e` | Open a file, or read this one again; `:e!` drops your changes |
| `:buffer name` `:bnext` `:bprevious` | `:b` `:bn` `:bp` | Show a buffer |
| `:bdelete [name]` | `:bd` | Close a buffer |
| `:ls` `:buffers` `:files` | | Choose a buffer |
| `:split` `:vsplit [file]` | `:sp` `:vs` | Divide the window |
| `:close` `:only` | `:clo` `:on` | Close this window, or the others |
| `:tabnew` `:tabedit [file]` | `:tabe` | Open a file in a tab |
| `:tabnext` `:tabprevious` `:tabclose` | `:tabn` `:tabp` `:tabc` | Move between tabs |
| `:substitute/pattern/text/flags` | `:s` | Replace; the flags are `g` and `i` |
| `:delete` `:yank` `:join` | `:d` `:y` `:j` | Work on lines |
| `:undo` `:redo` | `:u` `:red` | Undo and redo |
| `:set name` | `:se` | Change a setting (below) |
| `:colorscheme [name]` | `:colo` | Draw with a theme |
| `:help [command]` | `:h` | Describe a command |
| `:make [args]` `:!command` | `:mak` | Run a command, as [compile](processes.md) does |
| `:cnext` `:cprevious` `:copen` | `:cn` `:cp` `:cope` | The errors of the last run |
| `:lgrep text` `:lvimgrep /text/` | `:lgr` `:lv` | A [location list](#location-lists) of where a text is in the project |
| `:lbuffer` `:ldiagnostics` | `:lb` `:ldi` | A location list of the places this buffer's lines name, or of what is wrong in it |
| `:lopen` `:lclose` | `:lop` `:lcl` | Show the location list, or close it |
| `:lnext` `:lprevious` `:lfirst` `:llast` `:ll 3` | `:lne` `:lp` `:lfir` `:lla` | Go through it |
| `:tag name` `:tselect name` | `:ta` `:ts` | Go to a [tag](#tags), or choose among its places |
| `:tnext` `:tprevious` `:tfirst` `:tlast` `:pop` `:tags` | `:tn` `:tp` `:tf` `:tl` `:po` | Other places of the tag, go back, show the stack |
| `:pwd` | `:pw` | Say which directory file names are read from |
| `:nohlsearch` | `:noh` | Accepted; Vyne keeps no search lit |
| `:marks` `:delmarks A B` | `:delm` | List the [capital marks](bookmarks.md#with-evil), or take some away |
| `:bookmarks` | `:bookm` | List the [bookmarks](bookmarks.md) |
| `:read file` `:read !command` | `:r` | Add a file's lines, or what a command prints, after the line; `:0r` before the first |
| `:3,7!command` | | Put those lines [through a command](#lines-through-commands) |
| `:global/pattern/command` | `:g` | Do `d`, `s/old/new/` or `normal keys` to the lines that match |
| `:vglobal` `:global!` | `:v` `:g!` | The same to the lines that do not |
| `:normal keys` | `:norm` | Type keys in normal state, at the cursor or on each line of a range |
| `:args [files]` | `:ar` | Set the argument list to files and open the first, or show the list |
| `:next` `:previous` `:first` `:last` | `:n` `:prev` `:N` `:fir` `:la` | Open another file of the argument list |

`!` after a command forces it where it would refuse: `:q!`, `:w!`, `:bd!`.

**Every Vyne command can be run too**, as with `M-x`: `:find-references`, `:compile`.
They are offered by any part of their name. One run after a range finds those lines
selected. Where a name is both, the Vim command is meant, unless the name has a `-`.

`:set` takes `number`, `relativenumber`, `wrap`, `list`, `cursorline`, `tabstop=4`,
`shiftwidth=2`, `scrolloff=3`, their short names and `no` forms, and any
[setting](configuration.md) of Vyne's by its own name. `name?` says what it is. What
`:set` changes, it changes for the whole editor.

### Lines through commands

`!` and a motion, `!!`, `!` on a selection, or `:` with a range and `!`, runs the
command with the lines as its input and puts what it prints in their place. `:sort` is
`:%!sort`. The command is run by the `compile-shell` setting's shell, in the project or
else the buffer's directory, and what it writes of errors is part of what it prints.

The lines are changed when the command ends, and only if it succeeded, their buffer is
still the one shown and its text has not changed meanwhile. What a command that failed
printed stays in the buffer `*evil-filter*`. Starting another ends one still running.
Output is read as [a command's output](processes.md) is, so colour codes, carriage
returns and other control characters are lost; lines that hold control characters are
not filtered, and output of more than about 3 MB is refused. `.` does not repeat it.

Without a range, `:!command` runs the command as [compile](processes.md) does.

### The command-line window

`q:` lists the command lines you have entered, the latest first, and `q/` or `q?` the
searches. `RET` runs the chosen one in the buffer you came from, and `q` goes back. A
line there is chosen, not edited. The lists last while Vyne runs.

## Registers

`"` and a name before a delete, copy or paste uses that register: `"ayy`, `"ap`. A
capital adds to the register, `"0` holds what was copied last, and `"_` throws the text
away. Every delete and copy also goes on the [kill ring](killing.md), which is what you
paste with no register named, and with `"+`, `"*` or `""`. So `p` pastes what Emacs's
keys killed, and the system clipboard follows the clipboard setting.

[`C-x r s` and `C-x r i`](killing.md#registers) keep and insert text in the same registers,
and `C-x r y` inserts the block copied or deleted last.

## Macros

`q` and a name starts recording what you type, and `q` stops. `@` and the name plays it,
`@@` or `Q` plays the last again, and a number first plays it so often. `@:` runs the
last command line again. `C-x (`, `C-x )` and `C-x e` [record and play](editing.md#keyboard-macros)
too, and `Q` plays the last one, whichever way it was recorded. Macros are kept apart from
the text registers. Recording and
`.` hold up to 2048 keys.

## Windows, the language server and lists

| Keys | Does |
|---|---|
| `C-w s` `C-w v` | Divide the window |
| `C-w h j k l` | Go to the window on that side; `C-w w` the next, `C-w W` the one before |
| `C-w c` `C-w q` `C-w o` | Close the window, or the others |
| `C-w + - < >` | Change its size |
| `C-w _` `C-w \|` `C-w =` | As tall, or as wide, as it can be; every window back to the size it was made with |
| `C-w u` `C-w D` | [Pop a window out](display-rules.md#popping-out-and-docking) as a floating popup, and dock the popup back |
| `C-w H` `J` `K` `L` | Move the popup to the left, bottom, top or right edge; with no popup up, move the window you are in there, taking that whole side, as Vim's do |
| `ZZ` `ZQ` | Close the window, saving or not |
| `C-^` | The buffer shown before |
| `gt` `gT` | The next and previous tabs |
| `gd` `gD` | Definition and declaration; without a server, the word's first place |
| `C-]` `C-t` | Jump to a [tag](#tags), and back |
| `[t` `]t` `[T` `]T` | Places that match the latest tag: before, after, first, last |
| `[l` `]l` `[L` `]L` | [Location list](#location-lists): before, after, first, last |
| `grr` `grn` `gra` `gri` `grt` `grx` | References, rename, code actions, implementation, type, code lens |
| `K` | Say what is at the cursor |
| `gO` `gx` `gf` | The buffer's symbols; the link or file at the cursor |
| `[d` `]d` `[D` `]D` | Diagnostics: before, after, first, last |
| `C-w d` | Say what is wrong on the line |
| `[q` `]q` `[Q` `]Q` | Errors of the last command run: before, after, first, last |
| `[b` `]b` `[B` `]B` | Buffers: before, after, first, last |
| `[a` `]a` `[A` `]A` | Files of the argument list: before, after, first, last |
| `[c` `]c` | [Changed lines](git.md#going-between-changes), or changed parts of a diff |
| `za` `zo` `zc` `zR` `zM` | Fold and unfold |
| `zf` `zF` `zd` `zE` | Make a [fold of your own](#folds), and forget one or all |
| `zA` | `fold-cycle`: all folded, one level, all open |
| `[s` `]s` | [Misspelled words](spelling.md): before, after |
| `z=` `zg` `zG` | Correct the word at the cursor; keep it in your dictionary; ignore it until Vyne stops |

## Folds

`zf` is an operator: `zfap` folds a paragraph, `zfj` this line and the next, `3zfj` this
one and three more, `zfG` the rest of the text, and `zf` on a selection of any kind the
lines it touches. `3zF` folds three lines. A fold takes whole lines, whatever the motion,
and leaves the cursor on its first. It [is remembered](syntax.md#folding-by-hand) when it
is opened, so `za` and `zc` close it again, until `zd` forgets the one at the cursor or
`zE` all in the window. `zR` opens them and `zM` closes them, with the parts of the syntax.

## Location lists

A location list is a list of places that belongs to a window, as in Vim. `:lgrep` and
`:lvimgrep` fill it with where a text is in the project and go to the first; `:lbuffer`
with the places the lines of this buffer name, such as a compilation's output; and
`:ldiagnostics` with what is wrong in this buffer. `:lopen` shows it in a popup, where
`RET` or a click goes to a line's place and `q` closes it. `]l` and `[l` step through
it. There is no `:lmake`: run `:make`, then `:lbuffer` in its output. `:lvimgrep` takes
no file patterns, and its text is searched for as [project search](project-search.md) does.

## Tags

`C-]` goes to the definition of the word at the cursor and remembers where you were;
`C-t` or `:pop` goes back. With a [language server](language-servers.md) the server answers.
Without one, Vyne reads the nearest `tags` file at or above the file's directory, in
the format `ctags` writes, and without that goes to the word's first place. When
several places match, `]t` and `[t` go through them. `:tag name` looks a name up in the
`tags` file. A tags file's search patterns are matched as plain text.

## The leader keys

The leader key, `SPC`, begins these in normal, visual and motion state:

| After `SPC` | Does |
|---|---|
| `SPC` | Open a file of the project |
| `:` | Run a command by name |
| `,` | Switch buffer |
| `e` | The [explorer](explorer.md) |
| `bb` `bd` `bn` `bp` | Buffers: switch, kill, next, previous |
| `ca` `cf` `cr` `cs` | Code: actions, format, rename, this buffer's symbols |
| `fd` `ff` `fs` `fS` `fw` | Files: a directory, open, save, save several, write as |
| `gd` `gn` `gp` `gu` | [Changed lines](git.md#going-between-changes): what was there, next, previous, put back |
| `hb` `hf` `hk` `hm` `hv` `hx` | Help: bindings, function, key, mode, setting, command |
| `pb` `pc` `pd` `pf` `pp` | [Project](projects.md): buffer, compile, directory, file, another project |
| `qq` | Quit |
| `wh` `wj` `wk` `wl` `ww` | Go to the window left, below, above, right, or the next |
| `ws` `wv` `wq` `wo` `w=` | Windows: split below, split right, close, only this one, even sizes |

`SPC` therefore does not move the cursor, except after an operator (`dSPC`). With
[which-key](which-key.md) on, pausing after `SPC` lists what can follow.

Mappings of your own go after the same key, or after the local leader, `M-SPC`, for
those of one mode. In your init file:

```scheme
(set-setting! 'evil #t)
(evil-leader-bind "t t" "toggle-read-only")           ; SPC t t
(evil-leader-bind "w" "save-buffer")                  ; SPC w, in place of SPC w …
(evil-local-leader-bind "rust-mode" "c" "compile")    ; M-SPC c, in Rust files
```

A mapping takes the place of the keys in the table that it overlaps: one on `w` leaves
none of `SPC w …`.

Another key can lead, such as `,`. Set `evil-leader` before binding: the first
`evil-leader-bind` or `evil-local-leader-bind` after it moves the table's keys there,
and `SPC` moves the cursor again. Setting it alone moves nothing.

```scheme
(set-setting! 'evil-leader ",")
(evil-leader-bind "w" "save-buffer")                  ; , w
```

Bind keys that begin with `SPC` with `evil-leader-bind`: `bind-key-in` on `SPC` alone
is refused while longer keys begin with it.

Any other key is changed with `bind-key-in` and `unbind-key-in`, naming a state's mode:

```scheme
(bind-key-in "evil-normal-mode" "g r r" "project-find-file")
(unbind-key-in "evil-normal-mode" "K")
```

The modes are `evil-normal-mode`, `evil-insert-mode`, `evil-visual-mode`,
`evil-operator-mode`, `evil-replace-mode`, `evil-motion-mode` and `evil-emacs-mode`. A
key is looked up in the state's mode first, then in the major mode and then everywhere,
so what Evil leaves unbound keeps its usual meaning.

## Listings and help

The [leader key](#the-leader-keys) leads in these too, so `SPC` there no longer does
what it does with Evil off.

In a directory listing, help, a list of a language server's changes, a
[list of bookmarks](bookmarks.md#the-list), compilation
output and [what a change replaced](git.md#going-between-changes), `j`, `k`, `gg`, `G`, `C-d`, `C-u`, `C-f`, `C-b`, `C-o`, `/`, `?`, `0`, `m`,
`gt`, `gT`, `C-w`, numbers and `:` are Vim's, `gr` reads a directory or a list again, and every
other key does what it does there with Evil off: in help, `l` goes back. The
[explorer](explorer.md) keeps all of its own keys, which are Vim's already. Editing a
listing's names (`C-x C-q`) gives normal state.

## What is not there, or differs

- Spelling is [Vyne's own](spelling.md): `]s`, `[s`, `z=`, `zg` and `zG`, not `zw`, `zug`, `:spellgood`, or `:set spell`, which is the setting `spell-check`.
- `C-k` and `C-l` do nothing outside insert state.
- A fold of one line is not made, so `zF` needs a number; `zd` and `zE` forget only folds
  made by hand, as the others come from the text. There is no `zD`, `zj`, `zk`, `:fold`,
  `foldmethod` or `foldlevel`.
- `C-x` and `C-c` are Vyne's, so no number is taken one down, and `C-c` does not leave
  insert state. `C-h` outside insert state is help.
- `:w file` makes the buffer visit that file. Commands of Vim's not in the table above
  are not known. `:s` takes Vyne's regular expressions, with `&` and `\1` in the
  replacement, and asks nothing. `:g` takes only `d`, `s` and `normal`, and no more
  than 10,000 matching lines. `:args` takes names, not patterns with `*`.
- `:normal`, `:g` with `normal` and `@` on selected lines type at most 10,000 keys, and
  each change they make is undone by itself.
- A change made to a visual selection is not repeated by `.`. With `V`, the cursor is
  drawn at the end of its line. `J` with a number leaves the cursor where the first lines
  joined. More than one character pasted, or composed by an input method, goes into the
  buffer even in normal state; a single one counts as its key.
- `U` does not see changes made with Emacs's keys, and has nothing to put back after
  lines were added or taken. After `C-o`, a command typed on the `:` line leaves normal
  state rather than typing again.
- Registers, marks, jumps, macros and the last change are shared by everyone attached to
  one Vyne. Only capital marks are [kept between runs](bookmarks.md), and not digit
  marks.

[Every command and its keys](keys.md#evil).
