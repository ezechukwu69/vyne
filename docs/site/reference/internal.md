<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: internal

## `%after-recasing`

```scheme
(%after-recasing cx recase changes position)
```

Return where a position is once ranges have been changed by the procedure recase. Each change is a start, an end and how many bytes longer the range becomes, in order.

Example:

```scheme
(%after-recasing cx %upcase (list (list 0 (next-grapheme cx 0) 0)) 0)
```

## `%after-removing`

```scheme
(%after-removing ranges position)
```

Return where a position is once these ranges, which do not overlap, are removed.

Example:

```scheme
(%after-removing (list (list 0 2)) 5)
```

## `%argument-command`

```scheme
(%argument-command name description example)
```

Declare a command of the universal argument that runs the Rust helper of the same name. It is not offered in the command menu.

Example:

```scheme
(%argument-command "universal-argument"
  "Give the next command the argument four, four times more each time again; digits typed then give it a number instead."
  "C-u a")
```

## `%ask-to-save`

```scheme
(%ask-to-save cx ids)
```

Ask whether to save the first of the buffers of these numbers; with none, return #f.

Example:

```scheme
(%ask-to-save cx (%unsaved cx (list (buffer-id cx "*scratch*"))))
```

## `%back`

```scheme
(%back name colour attribute ...)
```

Return a theme's face that gives a background colour, with any of "bold", "italic" and "underline".

Example:

```scheme
(%back "bg" "#000000")
```

## `%backward?`

```scheme
(%backward? cx)
```

Return whether the primary cursor is at the start of its region.

Example:

```scheme
(%backward? cx)
```

## `%bind-key!`

```scheme
(%bind-key! keys name)
```

Bind a key sequence to the command of a name: see bind-key.

Example:

```scheme
(%bind-key! "C-c u" "undo")
```

## `%bind-key-in!`

```scheme
(%bind-key-in! keymap keys name)
```

Bind a key sequence in a keymap to the command of a name: see bind-key-in.

Example:

```scheme
(%bind-key-in! "minibuffer" "C-j" "minibuffer-accept")
```

## `%blank?`

```scheme
(%blank? text)
```

Return whether a text is only white space.

Example:

```scheme
(%blank? "  ")
```

## `%built-in`

```scheme
(%built-in name category description example)
```

Declare an interactive command that runs the Rust helper of the same name.

Example:

```scheme
(%built-in "newline" "editing"
  "Break the line at every cursor."
  "a RET b")
```

## `%character-end`

```scheme
(%character-end cx position)
```

Return where the character after a position ends, counting a carriage return before a line break as a character of its own.

Example:

```scheme
(%character-end cx 0)
```

## `%characters`

```scheme
(%characters cx position)
```

Return the two characters to swap at a position, as the start and end of each: those either side of it, or at the end of a line the two before it. At the start of the buffer, return the position the cursor goes to.

Example:

```scheme
(%characters cx 0)
```

## `%command`

```scheme
(%command name)
```

Return the command of a name as a value, which bind-key takes. Nothing checks that there is a command of that name.

Example:

```scheme
(%command "undo")
```

## `%command-name`

```scheme
(%command-name command)
```

Return the name of a command given as a value. Anything else is an error.

Example:

```scheme
(%command-name undo)
```

## `%command?`

```scheme
(%command? value)
```

Return whether a value is a command.

Example:

```scheme
(%command? undo)
```

## `%declare-command!`

```scheme
(%declare-command! name category description example)
```

Declare to the core a command that runs Scheme, without giving it a procedure: see define-command, which does both. A missing part is an error.

Example:

```scheme
(%declare-command! "shout" "editing" "Add an exclamation mark." "(shout cx)")
```

## `%declare-helper-command!`

```scheme
(%declare-helper-command! name helper category description example interactive)
```

Declare to the core a command that runs one of its Rust helpers: see define-helper-command, which also returns the command.

Example:

```scheme
(%declare-helper-command! "forward-too" "forward-char" "movement"
  "Move every cursor forward one character." "a C-b M-x forward-too" #t)
```

## `%define-setting!`

```scheme
(%define-setting! name value)
```

Define a setting: see define-setting.

Example:

```scheme
(%define-setting! "gutter-columns" 4)
```

## `%define-theme!`

```scheme
(%define-theme! name appearance faces)
```

Give the core a theme: see define-theme.

Example:

```scheme
(%define-theme! "plain" "dark" (list (list "text" "foreground" "#ffffff")))
```

## `%display`

```scheme
(%display cx name)
```

The procedure display-buffer calls: %show-buffer! until set-display-buffer-function! replaces it.

Example:

```scheme
(%display cx "*scratch*")
```

## `%document!`

```scheme
(%document! name category arguments description example)
```

Keep what help and the reference say about a function. Only the arguments may be empty; anything else missing is an error.

Example:

```scheme
(%document! "my-helper" "editing" "cx" "Do something." "(my-helper cx)")
```

## `%downcase`

```scheme
(%downcase cx text)
```

Return a text in lower case.

Example:

```scheme
(%downcase cx "Word")
```

## `%file-to-write`

```scheme
(%file-to-write cx answer)
```

Return the path to write to for an answer: the answer itself, or, if it ends in /, a file there with the name of the buffer's file, or of the buffer if it has none.

Example:

```scheme
(%file-to-write cx (buffer-directory cx))
```

## `%fore`

```scheme
(%fore name colour attribute ...)
```

Return a theme's face that gives a foreground colour, with any of "bold", "italic" and "underline".

Example:

```scheme
(%fore "text" "#ffffff" "bold")
```

## `%goto-line`

```scheme
(%goto-line cx number)
```

Move to the start of a line, counted from one: below one is the first line, and past the last is the end of the buffer. The primary cursor is the only one left. While selecting, the selection reaches there; otherwise the mark is left where the cursor was.

Example:

```scheme
(%goto-line cx 2)
```

## `%heads`

```scheme
(%heads cx)
```

Return the position of every cursor.

Example:

```scheme
(%heads cx)
```

## `%in-prompt`

```scheme
(%in-prompt name description example)
```

Declare a prompt's command that runs the Rust helper of the same name. It is not offered in the command menu.

Example:

```scheme
(%in-prompt "minibuffer-accept"
  "Answer the prompt with the selected candidate; on a directory, go into it."
  "C-x b RET")
```

## `%in-search`

```scheme
(%in-search name description example)
```

Declare a command of incremental search that runs the Rust helper of the same name. It is not offered in the command menu.

Example:

```scheme
(%in-search "isearch-delete-char"
  "Take back the latest change to the search: a character, or a move to a match."
  "a b M-< C-s a x DEL RET")
```

## `%kill`

```scheme
(%kill cx ranges direction)
```

Remove the ranges and keep their text as a kill, leaving cursors with nothing selected. After another kill, the text is added to it "before" or "after", as the direction says.

Example:

```scheme
(%kill cx (list (list 0 (next-grapheme cx 0))) "after")
```

## `%kill-answered`

```scheme
(%kill-answered cx answer id version)
```

Act on the answer to %kill-buffer's question: "yes" discards the buffer if its text still has that version, "save and then kill" does that, and anything else keeps it.

Example:

```scheme
(%kill-answered cx "no" (buffer-id cx "*scratch*") 0)
```

## `%kill-buffer`

```scheme
(%kill-buffer cx id)
```

Close the buffer of a number, first asking if it has a file and unsaved changes.

Example:

```scheme
(let ([id (buffer-id cx "notes.txt")]) (if id (%kill-buffer cx id) #f))
```

## `%kill-toward`

```scheme
(%kill-toward cx ranges forward)
```

Kill the ranges, going forward from the cursors if forward is true and back if not. With nothing in any of them, say which end of the text that is.

Example:

```scheme
(%kill-toward cx (list (list 0 (next-grapheme cx 0))) #t)
```

## `%kill-words`

```scheme
(%kill-words cx count)
```

Kill that many words from each cursor, back if the count is negative.

Example:

```scheme
(%kill-words cx 1)
```

## `%merged`

```scheme
(%merged ranges)
```

Return ranges, each a start and an end, in order, with those that overlap made one.

Example:

```scheme
(%merged (list (list 2 3) (list 0 1)))
```

## `%name-of`

```scheme
(%name-of command)
```

Return the name of a command given as a value or as its name. Anything else is an error, which is what bind-key says.

Example:

```scheme
(%name-of undo)
```

## `%no-region`

```scheme
(%no-region cx)
```

Say that the mark is not set, so there is no region.

Example:

```scheme
(%no-region cx)
```

## `%paired`

```scheme
(%paired cx marks)
```

Return pairs of a mark and a cursor: all of them if there are as many marks as cursors, and otherwise the primary ones.

Example:

```scheme
(%paired cx (list 0))
```

## `%prompt!`

```scheme
(%prompt! cx label command candidates)
```

Ask the user to choose among candidates, each a list of a text and perhaps a note. See prompt!.

Example:

```scheme
(%prompt! cx "Colour: " "pick-colour" (list (list "red")))
```

## `%prompt-keep!`

```scheme
(%prompt-keep! cx data)
```

Hand these strings back with the answer to the prompt the same command asks for. See prompt-with-data!.

Example:

```scheme
(%prompt-keep! cx (list "notes.txt"))
```

## `%recase-region`

```scheme
(%recase-region cx recase)
```

Change the text of the region with the procedure recase, or say that there is no region.

Example:

```scheme
(%recase-region cx %upcase)
```

## `%recase-words`

```scheme
(%recase-words cx recase)
```

Change with the procedure recase, such as %upcase, the text from each cursor to the end of the word after it, and move the cursor there.

Example:

```scheme
(%recase-words cx %upcase)
```

## `%region`

```scheme
(%region cx)
```

Return the region as pairs of a start and an end: what is selected, or else what lies between each cursor and its mark. Return #f if there is none.

Example:

```scheme
(%region cx)
```

## `%run-command`

```scheme
(%run-command name cx)
```

Run the procedure of a command that runs Scheme, with a command's context. This is how the editor runs it. A name with no procedure is an error.

Example:

```scheme
(%run-command "undo" cx)
```

## `%save-answered`

```scheme
(%save-answered cx answer ids)
```

Act on the answer to %ask-to-save's question about the first of these buffers, as save-some-buffers describes, and ask about the next.

Example:

```scheme
(%save-answered cx "q" (list (buffer-id cx "*scratch*")))
```

## `%select-at`

```scheme
(%select-at cx positions)
```

Put a cursor at each of these positions, with nothing selected.

Example:

```scheme
(%select-at cx (list 0))
```

## `%set-setting!`

```scheme
(%set-setting! name value)
```

Change a setting: see set-setting!.

Example:

```scheme
(%set-setting! "font-size" 16)
```

## `%setting`

```scheme
(%setting name)
```

Return a setting's value: see setting.

Example:

```scheme
(%setting "font-size")
```

## `%show-buffer!`

```scheme
(%show-buffer! cx name)
```

Show the buffer of a name in the window, without asking the display function: see display-buffer. It happens after the command's edits and its other requests. If a command asks twice, the last one counts. A name no buffer had when the command began is an error.

Example:

```scheme
(%show-buffer! cx "*scratch*")
```

## `%show-neighbouring-buffer`

```scheme
(%show-neighbouring-buffer cx step)
```

Show the buffer that many places after this one in the list of buffers, wrapping around. In a prompt, say that it has no neighbour.

Example:

```scheme
(%show-neighbouring-buffer cx 1)
```

## `%texts`

```scheme
(%texts cx ranges)
```

Return the text of each range.

Example:

```scheme
(%texts cx (list (list 0 0)))
```

## `%transpose`

```scheme
(%transpose cx pieces complaint)
```

At each cursor swap the two ranges that the procedure pieces, such as %characters or %words, finds there, and put the cursor after the second. Say the complaint if one finds nothing and none swaps.

Example:

```scheme
(%transpose cx %characters "Nothing to swap")
```

## `%unsaved`

```scheme
(%unsaved cx ids)
```

Return those of the buffers of these numbers that have a file and unsaved changes.

Example:

```scheme
(%unsaved cx (list (buffer-id cx "*scratch*")))
```

## `%upcase`

```scheme
(%upcase cx text)
```

Return a text in upper case.

Example:

```scheme
(%upcase cx "word")
```

## `%words`

```scheme
(%words cx position)
```

Return the two words to swap at a position, as the start and end of each. Without two words, return the position.

Example:

```scheme
(%words cx 0)
```
