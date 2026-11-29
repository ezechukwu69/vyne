<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: internal

## `%about-setting`

```scheme
(%about-setting name)
```

Return what help says a setting is.

Example:

```scheme
(%about-setting "font-size")
```

## `%add-font-lock!`

```scheme
(%add-font-lock! name kind value pattern face group)
```

Give the core a rule of font lock: see font-lock!.

Example:

```scheme
(%add-font-lock! "todo" "any" "" "TODO" "prompt" 0)
```

## `%add-font-lock-procedure!`

```scheme
(%add-font-lock-procedure! name kind value face)
```

Give the core a rule of font lock whose text a procedure picks out: see font-lock!.

Example:

```scheme
(%add-font-lock-procedure! "todo" "any" "" "prompt")
```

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

## `%annotated`

```scheme
(%annotated cx command)
```

Return the candidate M-x offers for a command, given as command-list gives it.

Example:

```scheme
(%annotated cx (list "undo" "Undo."))
```

## `%apropos`

```scheme
(%apropos cx part)
```

Return the page of the commands and functions that mention a text.

Example:

```scheme
(%apropos cx "undo")
```

## `%apropos-commands`

```scheme
(%apropos-commands cx part)
```

Return the page of the commands that mention a text.

Example:

```scheme
(%apropos-commands cx "undo")
```

## `%apropos-line`

```scheme
(%apropos-line name description)
```

Return the lines apropos shows for a name.

Example:

```scheme
(%apropos-line "undo" "Undo your latest change.")
```

## `%argument`

```scheme
(%argument values name entry)
```

Return what a menu entry passes to actions, or #f if it is not set.

Example:

```scheme
(%argument (list) "help-menu" (car (%entries-of "help-menu")))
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

## `%ask`

```scheme
(%ask cx name reader values)
```

Ask for the next argument of a command, keeping those typed.

Example:

```scheme
(%ask cx "greet" (read-text "Name: ") (list))
```

## `%ask-buffer`

```scheme
(%ask-buffer cx label command)
```

Ask which buffer to show, offering the others first, and run the command of a name with the answer.

Example:

```scheme
(%ask-buffer cx "Switch to buffer: " "switch-to-buffer")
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

## `%beside-data`

```scheme
(%beside-data cx)
```

Return what a hook run beside typing is about, or #f outside one.

Example:

```scheme
(%beside-data cx)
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

## `%binding-line`

```scheme
(%binding-line binding)
```

Return the line help shows for a binding, given as a list of keys and the command they run.

Example:

```scheme
(%binding-line (list "C-x C-s" "save-buffer"))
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

## `%buffer-annotated`

```scheme
(%buffer-annotated cx name)
```

Return the candidate offered for a buffer of this name.

Example:

```scheme
(%buffer-annotated cx "*scratch*")
```

## `%buffer-modes-page`

```scheme
(%buffer-modes-page cx)
```

Return the page describe-mode shows of the modes on in the buffer.

Example:

```scheme
(%buffer-modes-page cx)
```

## `%buffer-setting`

```scheme
(%buffer-setting cx name)
```

Return a setting's value in the command's buffer: see buffer-setting.

Example:

```scheme
(%buffer-setting cx "font-size")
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

## `%candidate-list`

```scheme
(%candidate-list candidates)
```

Return candidates with each that is a string made a list of it.

Example:

```scheme
(%candidate-list (list "red" (list "blue" "calm")))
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

## `%check-apart`

```scheme
(%check-apart entries)
```

Report two menu entries whose keys are the same, or of which one starts the other, as an error.

Example:

```scheme
(%check-apart (%entries-of "help-menu"))
```

## `%check-groups`

```scheme
(%check-groups groups)
```

Report entries of a menu's groups whose keys get in each other's way as an error.

Example:

```scheme
(%check-groups (list (list "A" (menu-switch "- v" "Say more" "v"))))
```

## `%check-keys`

```scheme
(%check-keys keys)
```

Return a key sequence written the one way keys are shown. One that cannot be read is an error.

Example:

```scheme
(%check-keys "C-c u")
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

## `%command-menu`

```scheme
(%command-menu cx)
```

Return the candidates M-x offers: the commands chosen lately first.

Example:

```scheme
(%command-menu cx)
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

## `%command-page`

```scheme
(%command-page cx name)
```

Return help's page about the command of a name, or #f if there is none.

Example:

```scheme
(%command-page cx "undo")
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

## `%declare-display-rule!`

```scheme
(%declare-display-rule! name kind value places size focus)
```

Give the core a display rule: see display-rule!. A size of 0 is none.

Example:

```scheme
(%declare-display-rule! "scratch" "name" "*scratch*" (list "this-window") 0 #t)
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

## `%declare-hint!`

```scheme
(%declare-hint! mode name line)
```

Tell the core the line to show for a name at the cursor in a mode: see documentation-source!.

Example:

```scheme
(%declare-hint! "toml-mode" "version" "version: text")
```

## `%declare-hook!`

```scheme
(%declare-hook! hook)
```

Tell the core that something is to be run for a hook, which it otherwise would not ask for: see add-hook!.

Example:

```scheme
(%declare-hook! "file-opened-hook")
```

## `%declare-input-mode!`

```scheme
(%declare-input-mode! name title description)
```

Give the core one of its input modes: see %define-input-mode.

Example:

```scheme
(%declare-input-mode! "isearch" "Isearch" "Search as you type.")
```

## `%declare-matching-style!`

```scheme
(%declare-matching-style! name)
```

Say that scripts have a matching style of a name, so that settings may take it.

Example:

```scheme
(%declare-matching-style! "ending")
```

## `%declare-mode!`

```scheme
(%declare-mode! name title description major)
```

Declare a mode to the core, a major one if major is true, without a command: see define-major-mode and define-minor-mode.

Example:

```scheme
(%declare-mode! "focus-mode" "Focus" "Keep to the task." #f)
```

## `%declare-mode-files!`

```scheme
(%declare-mode-files! pattern mode)
```

Give files that match a pattern a major mode: see file-mode!.

Example:

```scheme
(%declare-mode-files! "*.conf" "text-mode")
```

## `%declare-pasting!`

```scheme
(%declare-pasting! command)
```

Tell the core that a command reads the clipboard: see command-reads-clipboard!.

Example:

```scheme
(%declare-pasting! "yank")
```

## `%default-values`

```scheme
(%default-values)
```

Return the values a menu starts with: the saved defaults of every menu.

Example:

```scheme
(%default-values)
```

## `%define-face!`

```scheme
(%define-face! name attributes)
```

Give the core a face's look in themes that give it none: see define-face.

Example:

```scheme
(%define-face! "todo" (list "bold"))
```

## `%define-input-mode`

```scheme
(%define-input-mode name title description)
```

Declare one of the modes the core puts a session's keys in for a while: minibuffer, isearch or universal-argument. No other name is taken.

Example:

```scheme
(%define-input-mode "isearch" "Isearch" "Search as you type.")
```

## `%define-mode`

```scheme
(%define-mode name title description major)
```

Declare a mode as %declare-mode! does: define-major-mode and define-minor-mode declare through it.

Example:

```scheme
(%define-mode "focus-mode" "Focus" "Keep to the task." #f)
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

## `%describe-at-point`

```scheme
(%describe-at-point cx)
```

Show help about the name at the cursor, or say that there is none.

Example:

```scheme
(%describe-at-point cx)
```

## `%describe-name`

```scheme
(%describe-name cx name)
```

Show help about the command and function of a name, or say that there is none.

Example:

```scheme
(%describe-name cx "undo")
```

## `%dired-put-away!`

```scheme
(%dired-put-away! cx)
```

Close \*file changes\*, once what it listed is done with.

Example:

```scheme
(%dired-put-away! cx)
```

## `%dired-want!`

```scheme
(%dired-want! cx)
```

Have the directory this session opens next shown as a listing, whatever the setting directory-view says.

Example:

```scheme
(%dired-want! cx)
```

## `%dired-wanted?`

```scheme
(%dired-wanted? cx)
```

Return whether %dired-want! was called for this session, and forget that it was.

Example:

```scheme
(%dired-wanted? cx)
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

## `%entries-of`

```scheme
(%entries-of name)
```

Return the entries of the menu of a name, in order. A menu there is none of is an error.

Example:

```scheme
(%entries-of "help-menu")
```

## `%entry-help`

```scheme
(%entry-help entry)
```

Return the line that says what a menu entry is.

Example:

```scheme
(%entry-help (car (%entries-of "help-menu")))
```

## `%explorer-directory`

```scheme
(%explorer-directory cx)
```

Return the folder at the cursor of the explorer, or #f in any other buffer.

Example:

```scheme
(%explorer-directory cx)
```

## `%explorer-set`

```scheme
(%explorer-set names)
```

Return a hash holding each of the names.

Example:

```scheme
(%explorer-set (list "a"))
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

## `%filled`

```scheme
(%filled text)
```

Return a text broken into lines of help's width between its words.

Example:

```scheme
(%filled "A long sentence.")
```

## `%first-hundred`

```scheme
(%first-hundred answers)
```

Return the first hundred of a list, or all of a shorter one.

Example:

```scheme
(%first-hundred (list "a" "b"))
```

## `%first-of`

```scheme
(%first-of names count)
```

Return the first count of a list, or all of it if it is shorter.

Example:

```scheme
(%first-of (list "a" "b") 1)
```

## `%first-sentence`

```scheme
(%first-sentence text)
```

Return a text up to the end of its first sentence.

Example:

```scheme
(%first-sentence "One. Two.")
```

## `%flag`

```scheme
(%flag entry)
```

Return a menu entry with its last part a string.

Example:

```scheme
(%flag (list "Menu" "?" "Help" "" #f))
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

## `%forget-answers!`

```scheme
(%forget-answers!)
```

Forget the answers the scripts recall.

Example:

```scheme
(%forget-answers!)
```

## `%forget-history!`

```scheme
(%forget-history! cx)
```

Forget the answers the editor keeps, and remove the file that keeps them between runs: see the command forget-history.

Example:

```scheme
(%forget-history! cx)
```

## `%forget-listing`

```scheme
(%forget-listing number)
```

Let go of a listing of a directory that will not be used. A number that is none does nothing.

Example:

```scheme
(%forget-listing 0)
```

## `%function-page`

```scheme
(%function-page name)
```

Return help's page about the function of a name, or #f if it has no documentation.

Example:

```scheme
(%function-page "replace!")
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

## `%help-candidate`

```scheme
(%help-candidate cx name)
```

Return the candidate a help prompt offers for a name.

Example:

```scheme
(%help-candidate cx "undo")
```

## `%help-names`

```scheme
(%help-names cx)
```

Return the names of the commands and functions, each once, in order.

Example:

```scheme
(length (%help-names cx))
```

## `%help-show`

```scheme
(%help-show cx text)
```

Make the \*help\* buffer hold a text and display it, without keeping it among help's pages: see show-documentation!.

Example:

```scheme
(%help-show cx "Help")
```

## `%history-name`

```scheme
(%history-name name)
```

Return the name under which the arguments a menu has used are remembered.

Example:

```scheme
(%history-name "help-menu")
```

## `%hook-beside!`

```scheme
(%hook-beside! id hook cx)
```

Run what is added to a hook that follows typing, as the task of a number.

Example:

```scheme
(%hook-beside! 1 "idle-hook" cx)
```

## `%hooked`

```scheme
(%hooked hook)
```

Return what has been added to a hook, as lists of a name and a procedure.

Example:

```scheme
(%hooked "file-opened-hook")
```

## `%hooked-but`

```scheme
(%hooked-but hook name)
```

Return what has been added to a hook under other names than this one.

Example:

```scheme
(%hooked-but "file-opened-hook" "greet")
```

## `%in-name?`

```scheme
(%in-name? text)
```

Return whether a character can be part of a name.

Example:

```scheme
(%in-name? "a")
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

## `%indented`

```scheme
(%indented text)
```

Return a text with each line indented by two spaces.

Example:

```scheme
(%indented "a\nb")
```

## `%joined`

```scheme
(%joined parts)
```

Return strings joined by tabs.

Example:

```scheme
(%joined (list "a" "b"))
```

## `%keep-answer!`

```scheme
(%keep-answer! name answer)
```

Keep an answer under a name as the latest of its answers, for recall.

Example:

```scheme
(%keep-answer! "find-file" "/tmp/a")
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

## `%leave-explorer!`

```scheme
(%leave-explorer! cx)
```

Move to another window if the buffer is the explorer.

Example:

```scheme
(%leave-explorer! cx)
```

## `%lines`

```scheme
(%lines words line lines width)
```

Return the lines given and the words after them, the line being made first, put in lines no longer than a width where the words allow.

Example:

```scheme
(%lines (list "one" "two") "" (list) 5)
```

## `%link`

```scheme
(%link name)
```

Return a name marked to be shown as a link in a page of help.

Example:

```scheme
(%link "undo")
```

## `%local-kind`

```scheme
(%local-kind where)
```

Return the kind of buffers a list names, as the core takes it.

Example:

```scheme
(%local-kind (list "mode" "help-mode"))
```

## `%local-value`

```scheme
(%local-value where)
```

Return what a list of buffers names.

Example:

```scheme
(%local-value (list "mode" "help-mode"))
```

## `%lock-match!`

```scheme
(%lock-match! id name lines)
```

Start the task of a number, which asks the procedure of a rule of font lock about some lines.

Example:

```scheme
(function? %lock-match!)
```

## `%lock-procedures`

```scheme
(%lock-procedures)
```

The procedures of the font lock rules that have one, by the rules' names.

Example:

```scheme
(hash-keys->list %lock-procedures)
```

## `%make-entry`

```scheme
(%make-entry kind keys description what)
```

Return a menu entry, once its keys and description are in order.

Example:

```scheme
(%make-entry "switch" "- v" "Say more" "verbose")
```

## `%matched-rules!`

```scheme
(%matched-rules! cx names)
```

Say which display rules that match by a procedure match the buffer this command is showing: see display-buffer.

Example:

```scheme
(%matched-rules! cx (list))
```

## `%matching-rules`

```scheme
(%matching-rules cx name)
```

Return the names of the display rules whose procedures match the buffer of a name.

Example:

```scheme
(%matching-rules cx "*scratch*")
```

## `%matching-style-names`

```scheme
(%matching-style-names)
```

The names of the matching styles scripts define, in the order first defined.

Example:

```scheme
(length %matching-style-names)
```

## `%matching-styles`

```scheme
(%matching-styles)
```

The procedures of the matching styles scripts define, by name.

Example:

```scheme
(hash-keys->list %matching-styles)
```

## `%mentions?`

```scheme
(%mentions? text part)
```

Return whether a text holds another, whatever the case of letters.

Example:

```scheme
(%mentions? "Undo" "undo")
```

## `%menu-choose`

```scheme
(%menu-choose cx command keys stack help values)
```

Do what choosing the keys of an open menu does.

Example:

```scheme
(%menu-choose cx "help-menu" "?" (list "help-menu") #f (list))
```

## `%menu-command`

```scheme
(%menu-command cx name)
```

Open the menu of a name, or go on with it after a choice or a value typed.

Example:

```scheme
(%menu-command cx "help-menu")
```

## `%menu-open`

```scheme
(%menu-open cx command stack help values)
```

Show the menu first in the stack, for a command to go on with.

Example:

```scheme
(%menu-open cx "help-menu" (list "help-menu") #f (list))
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

## `%mode-choices`

```scheme
(%mode-choices)
```

Return the modes there are, as candidates for a prompt.

Example:

```scheme
(%mode-choices)
```

## `%mode-keys`

```scheme
(%mode-keys cx name)
```

Return the lines for the keys that the keymap of a mode binds, or one saying there are none.

Example:

```scheme
(%mode-keys cx "help-mode")
```

## `%mode-lines`

```scheme
(%mode-lines cx name)
```

Return the lines describe-mode shows for a mode: its name, what it is and its keys.

Example:

```scheme
(%mode-lines cx "text-mode")
```

## `%name`

```scheme
(%name name)
```

Return a name given as a symbol or a string as a string.

Example:

```scheme
(%name 'line-numbers)
```

## `%name-at-point`

```scheme
(%name-at-point cx)
```

Return the name around the cursor or just before it, or an empty string.

Example:

```scheme
(%name-at-point cx)
```

## `%name-end`

```scheme
(%name-end cx position limit)
```

Return where the name from a position ends, no further on than the limit.

Example:

```scheme
(%name-end cx 0 (buffer-size cx))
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

## `%name-start`

```scheme
(%name-start cx position limit)
```

Return where the name that reaches a position starts, no further back than the limit.

Example:

```scheme
(%name-start cx (buffer-size cx) 0)
```

## `%named-mode-page`

```scheme
(%named-mode-page cx name)
```

Return the page describe-mode shows of a mode chosen by name.

Example:

```scheme
(%named-mode-page cx "help-mode")
```

## `%next-style`

```scheme
(%next-style style)
```

Return the way of matching that minibuffer-cycle-matching goes to after one.

Example:

```scheme
(%next-style "words")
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

## `%open-menu!`

```scheme
(%open-menu! cx command title entries data)
```

Show a menu when the command ends: see define-menu. Each entry is a list of five strings: the heading it is under, its keys, its description, a value shown after that, and anything if it is set or an empty string. Choosing an entry closes the menu and runs the command named, whose command-data is the keys followed by the data.

Example:

```scheme
(%open-menu! cx "help-menu" "Title" (list (list "Group" "a" "An entry" "" "")) (list))
```

## `%open-place!`

```scheme
(%open-place! cx place)
```

Show the file of a place that definition-place gave, at its line.

Example:

```scheme
(%open-place! cx (definition-place "display-buffer"))
```

## `%ordered`

```scheme
(%ordered names)
```

Return names in order, with those that begin with % after the rest.

Example:

```scheme
(%ordered (list "%b" "a"))
```

## `%padded`

```scheme
(%padded text width)
```

Return a text with spaces after it up to a width.

Example:

```scheme
(%padded "C-f" 8)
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

## `%parts`

```scheme
(%parts text)
```

Return what tabs separate in a string.

Example:

```scheme
(%parts "a")
```

## `%past-answers`

```scheme
(%past-answers name)
```

Return the answers given to a command's prompts, the latest first.

Example:

```scheme
(%past-answers "find-file")
```

## `%place`

```scheme
(%place past text)
```

Return where a text is among past answers, counting from zero, or -1.

Example:

```scheme
(%place (list "a") "a")
```

## `%place-of`

```scheme
(%place-of item items)
```

Return where in a list an item first is, from zero, or #f.

Example:

```scheme
(%place-of "b" (list "a" "b"))
```

## `%predicates`

```scheme
(%predicates)
```

The procedures of the display rules that match by one, by the rule's name.

Example:

```scheme
(hash-keys->list %predicates)
```

## `%prompt!`

```scheme
(%prompt! cx label command candidates)
```

Ask the user to choose among candidates, each a list of a text and then perhaps a note, a kind and a key. See prompt!.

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

## `%prompt-source!`

```scheme
(%prompt-source! cx label command source)
```

Ask the user to choose among the candidates a source of this number finds for the input. See prompt!.

Example:

```scheme
(%prompt-source! cx "Colour: " "pick-colour" 1)
```

## `%read-arguments`

```scheme
(%read-arguments cx name readers procedure)
```

Ask for a command's arguments one after another, then call its procedure with them.

Example:

```scheme
(%read-arguments cx "greet" (list (read-text "Name: ")) message!)
```

## `%read-value`

```scheme
(%read-value reader typed)
```

Return what was typed as the value a reader is for, or #f if it is none.

Example:

```scheme
(%read-value (read-number "Times: ") "2")
```

## `%recall!`

```scheme
(%recall! cx older)
```

Put in a prompt's input the answer that many places older than the one it holds.

Example:

```scheme
(%recall! cx 1)
```

## `%recalled`

```scheme
(%recalled values name older)
```

Return the values with a menu set as it was used one step further back, or with older -1 later, or #f where there is no further to go.

Example:

```scheme
(%recalled (list) "help-menu" 1)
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

## `%remember!`

```scheme
(%remember! cx name answer)
```

Have the editor keep an answer under a name, as it keeps those to prompts.

Example:

```scheme
(%remember! cx "menu:greet-menu" "- l")
```

## `%remember-answer!`

```scheme
(%remember-answer! name context)
```

Keep the answer a command is given, if it is given one.

Example:

```scheme
(%remember-answer! "find-file" cx)
```

## `%remove-display-rule!`

```scheme
(%remove-display-rule! name)
```

Take a display rule from the core: see remove-display-rule!.

Example:

```scheme
(%remove-display-rule! "scratch")
```

## `%remove-font-lock!`

```scheme
(%remove-font-lock! name)
```

Take a rule of font lock from the core: see remove-font-lock!.

Example:

```scheme
(%remove-font-lock! "todo")
```

## `%restore-answers!`

```scheme
(%restore-answers! kept)
```

Take in the answers an earlier run kept: lists of a command's name followed by its answers, the latest first. Answers given since stay ahead of them.

Example:

```scheme
(%restore-answers! (list (list "find-file" "/tmp/a")))
```

## `%restore-menu-defaults!`

```scheme
(%restore-menu-defaults! kept)
```

Take in the saved defaults of menus: lists of a menu's name followed by its keys and values, each joined by a tab.

Example:

```scheme
(%restore-menu-defaults! (list (list "greet-menu" "- l\ton")))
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

## `%run-hooks`

```scheme
(%run-hooks hooks context)
```

Run each of these hooks, each a list of its name and then what it is about, with a command's context. The core asks for this when hooks are due.

Example:

```scheme
(%run-hooks (list (list "buffer-killed-hook" "notes.txt" "")) cx)
```

## `%runs`

```scheme
(%runs name)
```

Return a menu action's procedure that runs the command of a name.

Example:

```scheme
(%runs "undo")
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

## `%save-defaults!`

```scheme
(%save-defaults! cx menu values)
```

Have the editor keep a list of strings as the saved defaults of the menu of a name, or with none forget them.

Example:

```scheme
(%save-defaults! cx "greet-menu" (list))
```

## `%save-menu-defaults!`

```scheme
(%save-menu-defaults! cx name values)
```

Make what is set in a menu its saved defaults, and say so.

Example:

```scheme
(%save-menu-defaults! cx "help-menu" (list))
```

## `%scale-text!`

```scheme
(%scale-text! cx to)
```

Set the text scale to a number of steps, held within bounds, and say what it is.

Example:

```scheme
(%scale-text! cx 0)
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

## `%session`

```scheme
(%session cx)
```

Return the number of the session the command was run in.

Example:

```scheme
(%session cx)
```

## `%set-face!`

```scheme
(%set-face! name attributes)
```

Give the core a face's look in every theme, or with no attributes take it back: see set-face!.

Example:

```scheme
(%set-face! "current-line" (list "background" "#202830"))
```

## `%set-in`

```scheme
(%set-in values name)
```

Return what is set in the menu of a name, as keys and values joined by tabs, in the order the menu lists them.

Example:

```scheme
(%set-in (list) "help-menu")
```

## `%set-linked-text!`

```scheme
(%set-linked-text! cx name text links)
```

As set-buffer-text!, with stretches of the text to be shown as links: each a list of a start and an end, counted in bytes, in order and apart.

Example:

```scheme
(%set-linked-text! cx "*help*" "See undo." (list (list 4 8)))
```

## `%set-local-setting!`

```scheme
(%set-local-setting! kind value name to)
```

Give the core a setting's value in some buffers: see set-setting-for!.

Example:

```scheme
(%set-local-setting! "mode" "help-mode" "line-numbers" "off")
```

## `%set-matching-style!`

```scheme
(%set-matching-style! cx name own)
```

Match a prompt's input in the way named: see set-matching-style!. Own says that a script defined a style of the name.

Example:

```scheme
(begin (prompt! cx "Colour: " "pick-colour" (list "red"))
       (%set-matching-style! cx "flex" #f))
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

## `%shown`

```scheme
(%shown values name heading entry)
```

Return a menu entry as %open-menu! takes it.

Example:

```scheme
(%shown (list) "help-menu" "Describe" (car (%entries-of "help-menu")))
```

## `%source-ask!`

```scheme
(%source-ask! request source input)
```

Start a task that finds a source's candidates for an input.

Example:

```scheme
(%source-ask! 0 0 "")
```

## `%source-end!`

```scheme
(%source-end! source request)
```

Forget the source of a closed prompt, and stop the task finding candidates for a request.

Example:

```scheme
(%source-end! 0 0)
```

## `%source-found!`

```scheme
(%source-found! id candidates)
```

Report the candidates a task found, each a list.

Example:

```scheme
(%source-found! 0 (list (list "red")))
```

## `%source-number!`

```scheme
(%source-number!)
```

Return a number for a new source.

Example:

```scheme
(%source-number!)
```

## `%source-page`

```scheme
(%source-page name)
```

Return the page that shows the source of a name, or #f if there is none.

Example:

```scheme
(%source-page "display-buffer")
```

## `%source-task-cancel!`

```scheme
(%source-task-cancel! request)
```

Drop the task finding candidates for a request, as %task-cancel! does.

Example:

```scheme
(%source-task-cancel! 0)
```

## `%source-task-new!`

```scheme
(%source-task-new! request)
```

Number a task that finds the candidates asked for.

Example:

```scheme
(%task-ids)
```

## `%sources`

```scheme
(%sources)
```

The sources of the prompts that are open or about to be, by number.

Example:

```scheme
(hash-keys->list %sources)
```

## `%stretches`

```scheme
(%stretches found)
```

Write the stretches a font lock procedure gave for a line as a string of numbers.

Example:

```scheme
(%stretches (list (list 0 4) (list 6 9)))
```

## `%style-match!`

```scheme
(%style-match! id name query candidates)
```

Start the task of a number, which asks a matching style which candidates a query matches.

Example:

```scheme
(function? %style-match!)
```

## `%task-cancel!`

```scheme
(%task-cancel! id)
```

Drop a task. Return #f if there is none, and otherwise the number of the worker running it, or 0.

Example:

```scheme
(%task-cancel! 0)
```

## `%task-clear-dead!`

```scheme
(%task-clear-dead!)
```

Forget the workers whose threads have ended, and report their tasks.

Example:

```scheme
(%task-clear-dead!)
```

## `%task-done!`

```scheme
(%task-done! id result)
```

Report what a task came to, as a list of strings.

Example:

```scheme
(%task-done! 0 (list))
```

## `%task-failed!`

```scheme
(%task-failed! id error)
```

Report that a task failed.

Example:

```scheme
(%task-failed! 0 "no")
```

## `%task-fill!`

```scheme
(%task-fill!)
```

Start workers until there are as many as are wanted.

Example:

```scheme
(%task-ids)
```

## `%task-ids`

```scheme
(%task-ids)
```

Return the numbers of the waiting and running tasks.

Example:

```scheme
(%task-ids)
```

## `%task-kept`

```scheme
(%task-kept)
```

Return the procedures of the tasks there still are.

Example:

```scheme
(%task-kept)
```

## `%task-lost!`

```scheme
(%task-lost! worker)
```

Forget a worker whose thread has ended.

Example:

```scheme
(%task-lost! 0)
```

## `%task-name`

```scheme
(%task-name id)
```

Return a task's name, or #f.

Example:

```scheme
(%task-name 0)
```

## `%task-new!`

```scheme
(%task-new! session name command)
```

Number a new task: see start-task!.

Example:

```scheme
(%task-ids)
```

## `%task-next!`

```scheme
(%task-next! worker)
```

Wait for the number of a worker's next task, or #f once the worker is to end.

Example:

```scheme
(%task-next! 0)
```

## `%task-ready!`

```scheme
(%task-ready! id)
```

Queue a task for a worker.

Example:

```scheme
(%task-ready! 0)
```

## `%task-result`

```scheme
(%task-result value)
```

Return what a task's procedure returned as the strings its command gets, or raise an error.

Example:

```scheme
(%task-result "done")
```

## `%task-run`

```scheme
(%task-run id procedure)
```

Run a task's procedure and report what it came to.

Example:

```scheme
(%task-run 0 (lambda () "done"))
```

## `%task-start!`

```scheme
(%task-start! id work)
```

Start the task of a number that has been added, to run a procedure.

Example:

```scheme
(function? %task-start!)
```

## `%task-stop!`

```scheme
(%task-stop! worker)
```

End the worker of a number that was at a task now dropped; #f and 0 are no worker.

Example:

```scheme
(%task-stop! #f)
```

## `%task-work`

```scheme
(%task-work)
```

The procedures of the waiting and running tasks, by number.

Example:

```scheme
(hash-keys->list %task-work)
```

## `%task-work-loop`

```scheme
(%task-work-loop worker)
```

Run tasks as the worker of a number until told to end.

Example:

```scheme
(%task-work-loop 0)
```

## `%task-worker!`

```scheme
(%task-worker!)
```

Return the number of a new worker, or #f if no more are wanted.

Example:

```scheme
(%task-ids)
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

## `%typed-command`

```scheme
(%typed-command name)
```

Return the key sequence that runs the command of a name by typing it after M-x.

Example:

```scheme
(%typed-command "undo")
```

## `%unmarked`

```scheme
(%unmarked cx page)
```

Return a page of help without its marks, and where its links are.

Example:

```scheme
(%unmarked cx (%link "undo"))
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

## `%unset-local-setting!`

```scheme
(%unset-local-setting! kind value name)
```

Take a setting's value for some buffers from the core: see unset-setting-for!.

Example:

```scheme
(%unset-local-setting! "mode" "help-mode" "line-numbers")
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

## `%use-menu!`

```scheme
(%use-menu! cx name values)
```

Remember what is set in a menu as its actions are given it.

Example:

```scheme
(%use-menu! cx "help-menu" (list))
```

## `%value-of`

```scheme
(%value-of values name keys)
```

Return the value set for a menu entry, or #f.

Example:

```scheme
(%value-of (list) "help-menu" "- c")
```

## `%without`

```scheme
(%without name names)
```

Return a list of names without those equal to name.

Example:

```scheme
(%without "b" (list "a" "b"))
```

## `%without-value`

```scheme
(%without-value values name keys)
```

Return the values set without that of a menu entry.

Example:

```scheme
(%without-value (list) "help-menu" "- c")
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

## `%workers`

```scheme
(%workers)
```

The threads that run tasks, by their numbers.

Example:

```scheme
(hash-keys->list %workers)
```

## `%written`

```scheme
(%written value)
```

Return a setting's value as Scheme writes it.

Example:

```scheme
(%written "bar")
```

## `%zed-colour`

```scheme
(%zed-colour text)
```

Return the red, green, blue and opacity of a colour written #rrggbb or #rrggbbaa, or #f.

Example:

```scheme
(%zed-colour "#ff000080")
```

## `%zed-face`

```scheme
(%zed-face style background face)
```

Return the line of code for a face imported from a theme of Zed's, or #f.

Example:

```scheme
(%zed-face (hash) "#000000" (car %zed-faces))
```

## `%zed-faces`

```scheme
(%zed-faces)
```

Which of Zed's colours each face takes when a theme is imported.

Example:

```scheme
(length %zed-faces)
```

## `%zed-get`

```scheme
(%zed-get object name)
```

Return the value under a name in an object read from JSON, or #f if there is none or it is null.

Example:

```scheme
(%zed-get (string->jsexpr "{}") "name")
```

## `%zed-hex-digits`

```scheme
(%zed-hex-digits text)
```

Return the number each character stands for in base 16, or #f for one that stands for none.

Example:

```scheme
(%zed-hex-digits "1f")
```

## `%zed-import`

```scheme
(%zed-import text)
```

Return the Scheme that defines the themes of a Zed theme file.

Example:

```scheme
(%zed-import "{\"themes\": [{\"name\": \"A\", \"style\": {}}]}")
```

## `%zed-line`

```scheme
(%zed-line text)
```

Write a text so that it fits in one line of a comment.

Example:

```scheme
(%zed-line "a\nb")
```

## `%zed-listed`

```scheme
(%zed-listed names)
```

Write names as comment lines.

Example:

```scheme
(%zed-listed (list "border.focused"))
```

## `%zed-lookup`

```scheme
(%zed-lookup style name)
```

Return what a theme of Zed's says under a name of %zed-faces, and the syntax entry it came from.

Example:

```scheme
(%zed-lookup (hash) "syntax.keyword")
```

## `%zed-name`

```scheme
(%zed-name text)
```

Write a theme's name from its letters and digits, with dashes between the words.

Example:

```scheme
(%zed-name "One Dark")
```

## `%zed-over`

```scheme
(%zed-over text under)
```

Return a colour mixed with the one under it as far as it is not opaque, or #f if it is none or cannot be seen.

Example:

```scheme
(%zed-over "#ffffff80" "#000000")
```

## `%zed-theme`

```scheme
(%zed-theme theme)
```

Write one theme of a Zed theme file as lines of Scheme.

Example:

```scheme
(%zed-theme (string->jsexpr "{\"name\": \"A\", \"style\": {}}"))
```

## `%zed-two-digits`

```scheme
(%zed-two-digits number)
```

Write a number below 256 as two digits of base 16.

Example:

```scheme
(%zed-two-digits 7)
```

## `%zed-unused`

```scheme
(%zed-unused style)
```

Return the names in a theme of Zed's style that no face takes.

Example:

```scheme
(%zed-unused (hash))
```
