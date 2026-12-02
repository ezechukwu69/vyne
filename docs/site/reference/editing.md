<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: editing

## `capitalized`

```scheme
(capitalized cx text)
```

Return a string with its first character in title case and the rest in lower case.

Example:

```scheme
(capitalized cx "vYNE")
```

## `changed-lines`

```scheme
(changed-lines before after)
```

Return the lines that differ between two texts with as many lines, as lists of the line's number from zero, the old line and the new, all strings. Texts with different numbers of lines are an error.

Example:

```scheme
(changed-lines "one\ntwo" "one\n2")
```

## `join-undo!`

```scheme
(join-undo! cx on)
```

With on true, have the changes of this command and of those after it in this buffer undone as one step, until a command calls this with #f, whose changes are the last of the step.

Example:

```scheme
(join-undo! cx #t)
```

## `query-replace-matches`

```scheme
(query-replace-matches text pattern replacement from to regexp every)
```

Return the matches that query-replace steps through in a text, from byte from while they end by byte to, as strings, three for each: where it starts, where it ends, in digits, and what replaces it. With regexp #t the pattern is a regular expression, whose ^ and $ are of lines, and in the replacement \\& and \\0 stand for what was matched, \\1 to \\9 for its groups and \\\\ for a backslash; otherwise the pattern and the replacement are text as they are. With every #f only the first is returned. A match of nothing is passed over.

Example:

```scheme
(query-replace-matches "a1 a2" "a([0-9])" "b\\1" 0 5 #t #t)
```

## `redo!`

```scheme
(redo! cx)
```

Redo the change the user last undid in the buffer, after the command's own edits.

Example:

```scheme
(redo! cx)
```

## `regexp-lines`

```scheme
(regexp-lines patterns text)
```

Return the lines of a text that one of some regular expressions fits, the first in the list that does counting: for each a list of the line's number from zero, then what the expression's first three groups hold, each empty if it holds nothing. All are strings. At most ten thousand lines are returned.

Example:

```scheme
(regexp-lines (list "^([a-z]+)=([0-9]+)") "a=1\nb\nc=3")
```

## `replace!`

```scheme
(replace! cx start end text)
```

Replace the text between two positions. Every edit of a command uses positions in the text the command was given, whatever its other edits do; edits must not overlap. Insertions at one place keep their order. The edits are made together when the command returns, as one undo step.

Example:

```scheme
(replace! cx 0 0 "> ")
```

## `replace-regexp-lines`

```scheme
(replace-regexp-lines text pattern replacement every)
```

Return a list of a text and how many matches were replaced in it, written in digits: in each of its lines the first match of a regular expression, or with every as #t all of them, is replaced. In the replacement & and \\0 stand for what was matched, \\1 to \\9 for its groups, \\n for a new line, \\t for a tab, and \\ before anything else for that character.

Example:

```scheme
(replace-regexp-lines "a=1" "([a-z])=([0-9])" "\\2=\\1" #f)
```

## `undo!`

```scheme
(undo! cx)
```

Undo the user's latest change in the buffer, after the command's own edits.

Example:

```scheme
(undo! cx)
```
