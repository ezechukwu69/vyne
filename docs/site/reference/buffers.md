<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: buffers

## `buffer-file`

```scheme
(buffer-file cx id)
```

Return the path of the file of the buffer of a number, or #f if it has none or is not open.

Example:

```scheme
(buffer-file cx (buffer-id cx "*scratch*"))
```

## `buffer-id`

```scheme
(buffer-id cx name)
```

Return the number of the open buffer of a name, or #f if there was none when the command began. A buffer keeps its number while it is open, and no later buffer is given it.

Example:

```scheme
(buffer-id cx "*scratch*")
```

## `buffer-line-range-of`

```scheme
(buffer-line-range-of cx id line)
```

Return where a line (from zero) of the buffer of a number starts and ends, before its line break, as a list of two byte positions, as the buffer was when the command began; #f if it was not open or has no such line.

Example:

```scheme
(buffer-line-range-of cx (buffer-id cx "*scratch*") 0)
```

## `buffer-modified?`

```scheme
(buffer-modified? cx id)
```

Return whether the buffer of a number had changes not saved when the command began, or #f if it is not open. A buffer without a file counts as changed once typed in.

Example:

```scheme
(buffer-modified? cx (buffer-id cx "*scratch*"))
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

## `buffer-name-of`

```scheme
(buffer-name-of cx id)
```

Return the name of the open buffer of a number, or #f if there was none when the command began.

Example:

```scheme
(buffer-name-of cx (buffer-id cx "*scratch*"))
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

## `buffer-read-only?`

```scheme
(buffer-read-only? cx id)
```

Return whether the text of the buffer of a number could not be changed by typing when the command began, or #f if it is not open.

Example:

```scheme
(buffer-read-only? cx (buffer-id cx "*scratch*"))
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

## `buffer-size-of`

```scheme
(buffer-size-of cx id)
```

Return the length in bytes of the text of the buffer of a number, as it was when the command began, or #f if it was not open.

Example:

```scheme
(buffer-size-of cx (buffer-id cx "*scratch*"))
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

## `buffer-substring-of`

```scheme
(buffer-substring-of cx id start end)
```

Return the text between two positions of the buffer of a number, as it was when the command began, or #f if it was not open. Positions count bytes from zero; ones outside the text or inside a character are an error.

Example:

```scheme
(buffer-substring-of cx (buffer-id cx "*scratch*") 0 0)
```

## `buffer-version`

```scheme
(buffer-version cx id)
```

Return how many changes the text of the buffer of a number had when the command began, or #f if it is not open.

Example:

```scheme
(buffer-version cx (buffer-id cx "*scratch*"))
```

## `discard-buffer!`

```scheme
(discard-buffer! cx id version)
```

As kill-buffer!, but the unsaved changes are lost with the buffer, if its text still has the version given: see buffer-version. Ask the user first.

Example:

```scheme
(let ([id (buffer-id cx "notes.txt")]) (if id (discard-buffer! cx id (buffer-version cx id)) #f))
```

## `display-buffer`

```scheme
(display-buffer cx name)
```

Show the buffer of a name where the display function puts it, which unless replaced is where the display rules say. Commands that show a buffer by name do it with this, so that one function decides for all of them. The window is chosen by the display rules: see display-rule!. A file being opened follows those rules but is not shown through this function.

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

## `enclosing-pair`

```scheme
(enclosing-pair cx position open close)
```

Return the start and end of the smallest pair of brackets that holds a position, either bracket included, or #f if none does. Open and close are each one punctuation character. Brackets in strings and comments count too.

Example:

```scheme
(enclosing-pair cx 0 "(" ")")
```

## `enclosing-tag`

```scheme
(enclosing-tag cx position inner)
```

Return the start and end of the smallest element, from its opening tag such as \<p> to its closing one, that holds a position, or with inner true what is between the tags; #f if none does. A tag never closed is passed over.

Example:

```scheme
(enclosing-tag cx 0 #t)
```

## `inhibit-read-only!`

```scheme
(inhibit-read-only! cx)
```

Let this command's edits change a buffer the user cannot type in, such as a directory listing. \*messages\* and prompts excepted.

Example:

```scheme
(inhibit-read-only! cx)
```

## `kill-buffer!`

```scheme
(kill-buffer! cx id)
```

Close the buffer of a number after the command's edits, with its other requests about buffers in the order made. Windows showing it show another. A buffer with a file and unsaved changes is kept, with a message; one being written is closed once that is done; \*messages\* is never closed, and a new empty \*scratch\* takes the place of a closed one. A number no buffer had when the command began is an error.

Example:

```scheme
(let ([id (buffer-id cx "notes.txt")]) (if id (kill-buffer! cx id) #f))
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

## `refresh-buffer-text!`

```scheme
(refresh-buffer-text! cx name text)
```

As set-buffer-text!, keeping each cursor on its line.

Example:

```scheme
(refresh-buffer-text! cx "*list*" "one\ntwo")
```

## `refresh-buffer-text-at!`

```scheme
(refresh-buffer-text-at! cx name text line)
```

As set-buffer-text!, putting every cursor in the buffer at the start of a line, counted from zero, or of the last one if there are fewer.

Example:

```scheme
(refresh-buffer-text-at! cx "*list*" "one\ntwo" 1)
```

## `refresh-buffer-text-faced-at!`

```scheme
(refresh-buffer-text-faced-at! cx name text line specs)
```

As refresh-buffer-text-at!, with faces put over lines of the text: specs is a list of strings, a line number (from zero) and then its faces written as "start end face" triples, joined by spaces, with bytes counted from the line's start, and the face a name a theme has. Later faces are over earlier ones.

Example:

```scheme
(refresh-buffer-text-faced-at! cx "*list*" "one\ntwo" 1 (list "0" "0 3 keyword"))
```

## `refresh-markdown-text!`

```scheme
(refresh-markdown-text! cx name markdown)
```

As set-markdown-text!, keeping each cursor on its line.

Example:

```scheme
(refresh-markdown-text! cx "*notes*" "# Notes")
```

## `set-buffer-read-only!`

```scheme
(set-buffer-read-only! cx on)
```

Stop the user typing in the command's buffer, or let them, after the command ends and before any text it sets with set-buffer-text!. \*messages\* and prompts cannot be changed so.

Example:

```scheme
(set-buffer-read-only! cx #f)
```

## `set-buffer-state-of!`

```scheme
(set-buffer-state-of! cx id read-only major)
```

In the buffer of a number, whether it is shown or not, make it read-only or not, and edit it in the major mode of a name, from when the command returns. \*messages\* cannot be changed so. For the buffer shown, give (buffer-id cx (buffer-name cx)).

Example:

```scheme
(set-buffer-state-of! cx (buffer-id cx "*scratch*") #f "text-mode")
```

## `set-buffer-text!`

```scheme
(set-buffer-text! cx name text)
```

Make the buffer of a name, one that only Vyne writes in, hold a text, after the command's edits, with every cursor in it at the start. The buffer is made if there is none, and display-buffer in the same command shows it. A buffer the user edits, a file's or \*messages\* is refused with a message.

Example:

```scheme
(begin (set-buffer-text! cx "*notes*" "Hello") (display-buffer cx "*notes*"))
```

## `set-diff-files!`

```scheme
(set-diff-files! cx name rows)
```

As set-diff-text!, for many files at once: rows is the flat list of strings that vc-git-diff returns, six for each file or commit header, which are written one after another, each file as set-diff-text! writes it, by the grammar its name has. A file that cannot be shown has a note under its heading, and one past the limits only a heading.

Example:

```scheme
(set-diff-files! cx "*diff*" (list))
```

## `set-diff-files-at!`

```scheme
(set-diff-files-at! cx name rows file new-line)
```

As set-diff-files!, with the cursor put on the heading of the file of that number (counted from 0, not counting a commit's header), or, if new-line is more than 0, on the heading of its changed part that holds that line of the new text.

Example:

```scheme
(set-diff-files-at! cx "*diff*" (list) 0 0)
```

## `set-diff-text!`

```scheme
(set-diff-text! cx name file old new grammar context)
```

As set-buffer-text!, with how the text new differs from the text old: a heading that names file and counts the lines that come and go, then each changed part under a heading with the lines it shows, among as many unchanged lines on either side as context says. Each line has a mark in a gutter and its number in the old text and in the new, and is in the faces of diffs. grammar names the grammar both are coloured by, such as "rust", or is empty for none; a name that no grammar has is an error.

Example:

```scheme
(begin (set-diff-text! cx "*diff*" "main.rs" "fn a() {}" "fn b() {}" "rust" 3) (display-buffer cx "*diff*"))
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

## `set-markdown-text!`

```scheme
(set-markdown-text! cx name markdown)
```

As set-buffer-text!, with Markdown shown formatted: its marks are left out, headings, emphasis, links and code are drawn in faces, and a block of code is set in and coloured by the grammar of the language it names. What language servers write is understood, not all of Markdown.

Example:

```scheme
(begin (set-markdown-text! cx "*notes*" "# Title\n\nSome `code`.") (display-buffer cx "*notes*"))
```

## `show-previous-buffer!`

```scheme
(show-previous-buffer! cx)
```

Show what the window showed before the buffer it shows now, after the command ends. If there is nothing, nothing happens.

Example:

```scheme
(show-previous-buffer! cx)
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

## `toggle-buffer-follow!`

```scheme
(toggle-buffer-follow! cx name)
```

After the command ends, turn follow mode of the log buffer of a name, such as a debug session's output, on or off, and say which. While it is on, every window showing the buffer goes to the end as text is added; while it is off, none moves, and the status line of the buffer says not following. A debug session's output is followed from the start.

Example:

```scheme
(toggle-buffer-follow! cx "*debug app*")
```

## `word-at`

```scheme
(word-at cx position)
```

Return the start and end of the word at a position or ending there, or #f if there is none. A word is letters, digits and \_, as names in programs are.

Example:

```scheme
(word-at cx 0)
```

## `word-boundary`

```scheme
(word-boundary cx position motion big)
```

Return where a motion over words goes from a position, as Vim counts words: runs of letters, digits and \_, runs of other marks, and empty lines. The motion is "next" for the start of the next word, "previous" for the start of this one or the one before, "end" for the last character of this word or the next, and "previous-end" for the last character of the one before. With big true, anything not blank is of one word.

Example:

```scheme
(word-boundary cx 0 "next" #f)
```

## `wrapped-lead`

```scheme
(wrapped-lead cx line columns tab)
```

Return how many columns the rows of a line after its first start in, the line counted from zero, when it is wrapped at so many columns with tab stops so far apart: the width of its indentation and its list marker or comment leader, at most half of the columns, or 0 if wrap-keeps-indent is off.

Example:

```scheme
(wrapped-lead cx 0 80 8)
```

## `wrapped-rows`

```scheme
(wrapped-rows cx line columns tab)
```

Return where each row of a line begins, the line counted from zero, when it is wrapped at so many columns with tab stops so far apart. The first is the line's start. For a client that draws scaled faces, lines about the cursor of a buffer that wraps are parted by the width their text is drawn at, as the window parts them. Rows after the first start where the line's indentation does, when wrap-keeps-indent is on.

Example:

```scheme
(wrapped-rows cx 0 80 8)
```
