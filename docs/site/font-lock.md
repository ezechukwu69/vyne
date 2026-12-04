# Colouring text

Font lock shows the text you choose in the face you choose. Say which text with a regular
expression, in your [init file](configuration.md#the-init-file) or [while Vyne
runs](live.md):

```scheme
(define-face 'todo 'foreground "#e5c07b" 'bold)
(font-lock! 'todo (list 'any) "TODO|FIXME" 'todo)
```

The [window](gui.md) shows it at once. The command-line client shows text only.

## A rule

```
(font-lock! name where pattern face)
(font-lock! name where pattern face group)
```

| Part | Means |
|---|---|
| name | A rule with the name of an earlier one replaces it |
| where | Which buffers the rule is about |
| pattern | A regular expression, matched in one line at a time, or a [procedure](#a-procedure) |
| face | How to show what it matches |
| group | Show only this group of each match; 0, or none, shows all of it |

Where is one of:

| Where | Buffers |
|---|---|
| `(list "any")` | All |
| `(list "mode" "text-mode")` | Those with that major or minor [mode](modes.md) |
| `(list "buffer" "notes.txt")` | The one of that name |
| `(list "pattern" "\\.log$")` | Those whose names a regular expression matches somewhere |

With a group, the rest of a match only says where to look. This shows the name in
`TODO(ann)`, and nothing else:

```scheme
(font-lock! 'assignee (list 'any) "TODO\\((\\w+)\\)" 'key 1)
```

In a Scheme string, write each backslash of the pattern twice. The syntax of patterns is
that of [Rust's regex crate](https://docs.rs/regex/latest/regex/#syntax); add `(?i)` in
front to ignore case.

`(remove-font-lock! 'todo)` takes a rule away.

## A procedure

Where no pattern can say which text, give a procedure in its place. It takes the text of
one line and returns a list of stretches, each a list of the character it starts at and
the one it ends before; the first character is 0. It takes no group. This shows every
number above 100:

```scheme
(define (large-numbers line)
  (let loop ([left (string->list line)] [at 0] [digits ""] [found '()])
    (define (counted)
      (define value (string->number digits))
      (if (and value (> value 100))
          (cons (list (- at (string-length digits)) at) found)
          found))
    (cond
      [(null? left) (reverse (counted))]
      [(char-digit? (car left))
       (loop (cdr left) (+ at 1) (string-append digits (string (car left))) found)]
      [else (loop (cdr left) (+ at 1) "" (counted))])))

(font-lock! 'large (list 'any) large-numbers 'key)
```

The procedure runs beside typing, which never waits for it. What it said of a line is
remembered by the line's text, so a line that changes loses its colouring until the
procedure has answered again. It sees a line alone: it has no command context, and what
it would learn from elsewhere is not asked for again until the rule is declared again.

It is given 2 seconds for the lines it is asked about, which are 200 at most. One that
takes longer, signals an error or returns something else three times in a row has its
rule removed, and each window is told why.

## Faces

A rule's face is one a theme has, such as `"key"` or `"muted"`, or one of your own:

| Function | Gives a face a look |
|---|---|
| `define-face` | In every theme that says nothing of it |
| `set-face!` | In every theme, whatever the theme says |

Both take the face's name and then its attributes: `"foreground"` or `"background"`, each
followed by a colour written `#rrggbb`, [`"weight"`](themes.md#weights) followed by a
number, and any of `"bold"`, `"italic"`, `"underline"` and `"strikethrough"`. A [theme of your
own](themes.md#your-own-theme) can list the face too, with a colour suited to it.

## What is drawn over what

Where rules overlap, the one declared last is drawn over the others. What it leaves out,
such as a colour behind the text, shows through from beneath. The selection, matches of a
search and help's links are drawn over font lock. Text keeps its colour under them,
except a colour that its face gave together with one behind the text: that pair goes
together, so that the text stays readable.

## Limits

- A rule cannot match across lines.
- Only the lines in sight are matched. In a line longer than 4 KB, only the part shown is,
  so `^` and `$` may match where that part begins and ends.
- There can be 250 rules, 120 of them Vyne's own: those for
  [directory listings](dired.md), named `dired-…`, for Git's letters in the explorer,
  named `explorer-git-…`, for the places [compiling](processes.md) names, named
  `compile-…`, for project search results, named `project-results-…`, and for the
  buffers of [Git and JJ](vc.md), named `vc-…`. A rule for a mode looks only through
  that mode's buffers. Every rule looks through the lines in sight each time the
  window is drawn again, so rules cost time as you type. In one test, 95 simple rules
  added about two thousandths of a second to a typical key and more to the slowest ones.
  Slow patterns, long lines and procedures were not timed.
- Procedures share the three threads of [tasks](tasks.md), so while three tasks run,
  their colouring waits.
- Very much text in sight, as with many rules over many long lines, is not all looked
  through, and the rules declared last are then left out. So are stretches past a few
  thousand.
- A rule for a buffer goes by its name: a later buffer of that name gets it too.

See the [functions](reference/style.md).
