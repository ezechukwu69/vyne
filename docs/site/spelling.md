# Spelling

Vyne underlines the words in sight that a dictionary lacks, once you pause, and lets you
go between them and mend them. It checks spelling, not grammar: grammar needs a language
server for it, which Vyne does not bring.

## What is checked

Spelling is a setting, `spell-check`, off unless a mode says otherwise: plain text,
Markdown and Git commit messages are checked, whole. In a buffer of code that you turn it
on for, only what the grammar calls a comment or a string is checked. Turn it on or off
for the buffer you are in with `M-x toggle-spell-check`.

```scheme
(set-setting-for! (list 'mode 'rust-mode) 'spell-check #t)
(set-setting-for! (list 'mode 'rust-mode) 'spell-scopes "comment")
(set-setting-for! (list 'mode 'python-mode) 'spell-scopes "comment string")
(set-setting! 'spell-check #f) ; everywhere that no mode or buffer says otherwise
```

`spell-scopes` is `all` for the whole buffer, or the names of the parts of the
[syntax](syntax.md) to check, separated by spaces: `comment` and `string` are those of
most grammars (`syntax-capture-names` of the [reference](reference/syntax.md) lists a buffer's). A buffer with no grammar and
without `all` is not checked.

Only the lines the window shows are checked, at most 3,000 words, and only once you have
paused, so that typing never waits. After scrolling, the new lines are checked when you
pause again. The marks follow edits and are made again at the next pause.

Left alone, as they are not plain words: those of one letter, in capitals (`HTTP`), with
a capital after the first letter (`camelCase`), next to a digit, `_`, `/`, `\`, `@`, `#`,
`$` or `%`, or in a name or path (`file.rs`, `std::fmt`).

The colour is the face `misspelling`, an underline in the theme's warning colour:
[change it with `set-face!`](themes.md#one-face-of-your-own).

## Going between and mending

| Keys | Evil | What it does |
|---|---|---|
| `M-g w` | `] s` | The next misspelled word, going round at the end |
| `M-g W` | `[ s` | The one before |
| `M-$` | `z =` | Choose a correction for the word at the cursor, or the next on its line |
| | `z g` | Keep the word in your dictionary |
| | `z G` | Ignore the word until Vyne stops |

`M-$` opens a list of the dictionary's suggestions, best first, and under them to add the
word to your dictionary or to ignore it until Vyne stops. Choosing a suggestion puts it
in the word's place; one change, which `C-/` undoes. `M-x spell-add-word` and `M-x
spell-ignore-word` do the last two without the list.

[Every command and its keys](keys.md#spelling).

## Your dictionary

Words you add are kept one to a line in `personal-dictionary.txt` in Vyne's state
directory (`~/.local/state/vyne` unless `VYNE_STATE_DIR` or `XDG_STATE_HOME` says
otherwise), for every buffer and every language. Edit the file by hand to take a word
back; it is read when Vyne starts.

## Languages

`en_US` (American English, from [SCOWL](https://github.com/ezechukwu69/vyne/blob/main/docs/spelling-notices.md)) comes with Vyne, and no
other dictionary is fetched by it. Any other Hunspell dictionary works: give the path of
its `.aff` or `.dic` file, with the other beside it, as `spell-language`, anywhere
settings can be given:

```scheme
(set-setting! 'spell-language "~/dictionaries/de_DE.dic")
(set-setting-for! (list 'pattern "\\.fr\\.md$") 'spell-language "~/dictionaries/fr")
```

Hunspell dictionaries are on most systems (`/usr/share/hunspell`, `/Library/Spelling`) and
in LibreOffice's extensions. Vyne reads UTF-8 ones; one in another encoding is refused
with a message. A dictionary is read the first time it is needed.

## What is not there

- Grammar and style.
- Phonetic suggestions (as the checker has none), and spelling in Markdown's code blocks
  is not told from other text.
- Neovim's `zw` and `zug`, `:spellgood` and spell files, and Neovim's rare-word and
  capitalisation checks.
