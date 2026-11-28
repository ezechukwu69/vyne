<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: buffers

## `%show-buffer!`

```scheme
(%show-buffer! cx name)
```

Show the buffer of a name in the window, without asking the display function: see display-buffer. It happens after the command's edits and its other requests. If a command asks twice, the last one counts. A name no buffer had when the command began is an error.

Example:

```scheme
(%show-buffer! cx "*scratch*")
```

## `buffer-name`

```scheme
(buffer-name cx)
```

Return the buffer's name.

Example:

```scheme
(message! cx (string-append "In " (buffer-name cx)))
```

## `buffer-names`

```scheme
(buffer-names cx)
```

Return the names of the open buffers, oldest first.

Example:

```scheme
(message! cx (car (buffer-names cx)))
```

## `buffer-path`

```scheme
(buffer-path cx)
```

Return the path of the buffer's file, or #f if it has none.

Example:

```scheme
(or (buffer-path cx) "no file")
```

## `buffer-size`

```scheme
(buffer-size cx)
```

Return the length of the buffer's text in bytes, which is the position of its end.

Example:

```scheme
(buffer-size cx)
```

## `buffer-substring`

```scheme
(buffer-substring cx start end)
```

Return the text between two positions. Positions count bytes from zero; one outside the text or inside a character is an error.

Example:

```scheme
(buffer-substring cx 0 (buffer-size cx))
```

## `display-buffer`

```scheme
(display-buffer cx name)
```

Show the buffer of a name where the display function puts it, which unless replaced is the window the command was run in. Commands that show a buffer by name do it with this, so that one function decides for all of them. A file being opened is not yet shown through it.

Example:

```scheme
(display-buffer cx "*scratch*")
```

## `display-buffer-function`

```scheme
(display-buffer-function)
```

Return the procedure display-buffer calls, which takes a command's context and a buffer's name.

Example:

```scheme
(display-buffer-function)
```

## `line-at`

```scheme
(line-at cx position)
```

Return the number, from zero, of the line a position is on.

Example:

```scheme
(line-at cx (buffer-size cx))
```

## `line-count`

```scheme
(line-count cx)
```

Return the number of lines. A text that ends with a line break has an empty last line.

Example:

```scheme
(line-count cx)
```

## `line-end`

```scheme
(line-end cx line)
```

Return the position where a line ends, before its line break.

Example:

```scheme
(buffer-substring cx (line-start cx 0) (line-end cx 0))
```

## `line-start`

```scheme
(line-start cx line)
```

Return the position where a line starts. Lines count from zero; one that does not exist is an error.

Example:

```scheme
(line-start cx 0)
```

## `next-grapheme`

```scheme
(next-grapheme cx position)
```

Return the position after the character, as a reader sees it, that follows a position; at the end, the end.

Example:

```scheme
(next-grapheme cx 0)
```

## `next-word`

```scheme
(next-word cx position)
```

Return the position where the word after a position ends, or the end of the text. A word is a run of letters and digits.

Example:

```scheme
(next-word cx 0)
```

## `previous-grapheme`

```scheme
(previous-grapheme cx position)
```

Return the position before the character, as a reader sees it, that precedes a position; at the start, zero.

Example:

```scheme
(previous-grapheme cx (buffer-size cx))
```

## `previous-word`

```scheme
(previous-word cx position)
```

Return the position where the word before a position starts, or zero.

Example:

```scheme
(previous-word cx (buffer-size cx))
```

## `set-display-buffer-function!`

```scheme
(set-display-buffer-function! procedure)
```

Replace the procedure display-buffer calls. To add to what is done now, keep the present procedure and call it: calling display-buffer from the new one would never end.

Example:

```scheme
(let ([show (display-buffer-function)])
  (set-display-buffer-function!
    (lambda (cx name)
      (message! cx name)
      (show cx name))))
```

## `text-size`

```scheme
(text-size cx text)
```

Return how many bytes a string takes, which is how far it moves the positions after it.

Example:

```scheme
(text-size cx "é")
```
