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

## `fill-lines!`

```scheme
(fill-lines! cx first last width tab comment)
```

Break each paragraph of the lines from first to last anew, so that none goes past so many columns, and return what the lines then hold. Comment marks, as paragraph-lines is told of them, quotation marks and the indentation of lists are kept. tab is how many columns a tab takes.

Example:

```scheme
(fill-lines! cx 0 0 80 8 "//")
```

## `fill-lines-as!`

```scheme
(fill-lines-as! cx first last layout tab comment)
```

Break each paragraph of the lines from first to last anew as fill-lines! does, but by layout: "sentences" for a line to each sentence, or "joined" for one line to the paragraph. Return what the lines then hold.

Example:

```scheme
(fill-lines-as! cx 0 0 "sentences" 8 "//")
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

## `paragraph-lines`

```scheme
(paragraph-lines cx line comment)
```

Return the first and last line of the paragraph that a line is in, or of the next after blank lines, or #f if there is none. Lines count from zero. A paragraph is ended by a blank line, the start of a list's item, a heading, and a line with other marks before its words: comment is what begins each line of a comment, such as //, or /\* for one whose lines may begin with a star, or an empty string.

Example:

```scheme
(paragraph-lines cx 0 "//")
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

## `undo-states!`

```scheme
(undo-states! cx buffer command)
```

After the command ends, run another with the command-data "undo-states", the number of the buffer asked about (see buffer-id), and six strings for each state the user's changes have brought its text through, up to the newest 1000, the newest first: the state's number, when it was made in seconds since 1970 ("" for the text before any change), "now" for the present one, "undo 2" or "redo 1" for one so many undos or redoes away and "" for one on another branch, "1" if it is as the file was saved, and the beginnings of the text its change put in and took out.

Example:

```scheme
(undo-states! cx (buffer-id cx "*scratch*") "undo-history-read")
```

## `undo-text!`

```scheme
(undo-text! cx buffer state command)
```

After the command ends, run another with the command-data "undo-text", the number of a state of a buffer's text, as undo-states! gives it, the number of a line from one, and up to 80 lines of the text in that state from there, about what its change did: each led by a space, by + if the change put it in or by - if the change took it out. If a change of someone else's is in the way of showing it, "blocked" and who come after the number instead.

Example:

```scheme
(undo-text! cx (buffer-id cx "*scratch*") 0 "undo-history-read")
```

## `undo-to!`

```scheme
(undo-to! cx how amount)
```

After the command's own edits, take the buffer's text to another state that the user's changes have brought it through, those undone and then typed over among them: with "steps", so many states later in the order they were made, or earlier if negative; with "seconds", the state it was in so many seconds after the present one was made, or before; with "state", the one of a number from undo-states!. What others have changed stays. If one of their changes is in the way, the text is left as it is and that is said.

Example:

```scheme
(undo-to! cx "steps" -1)
```
