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

## `%add-project!`

```scheme
(%add-project! directory path)
```

Keep the directory at a whole path among the roots added by hand in a directory, and return it as a root, without a / at its end. A path that is not a directory there is an error.

Example:

```scheme
(lambda () (%add-project! "/tmp/vyne" "/tmp"))
```

## `%add-syntax-query!`

```scheme
(%add-syntax-query! name kind query)
```

Add patterns to a grammar's query of a kind: see syntax-query!.

Example:

```scheme
(%add-syntax-query! "rust" "highlights" "(identifier) @name")
```

## `%added-projects`

```scheme
(%added-projects directory)
```

Return the roots added by hand that are kept in a directory; none for a directory that is not a whole path.

Example:

```scheme
(%added-projects "")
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

## `%agenda-change`

```scheme
(%agenda-change text org line what value today keywords)
```

Return the changes of a text that edit the heading at a line, from 0: what is cycle (the next keyword), state (the keyword value, which is taken off if the heading has it), scheduled or deadline (the date value as typed, as %agenda-dates reads it, or an empty string to take it away). Each change is the byte where it starts, where it ends and what takes the place; org says whether the text is Org's. A date that cannot be read is an error.

Example:

```scheme
(%agenda-change "## Task\n" #f 0 "cycle" "" "2026-12-02" "TODO | DONE")
```

## `%agenda-dates`

```scheme
(%agenda-dates typed today old)
```

Return what a prompt for a date offers for what has been typed, each a list of the date as a heading has it written, \<2026-12-14 Mon 18:00>, and how far off it is: two if the day and the month could be either way round, and the days near today if nothing is typed. The date old, or an empty string, is the one there was: a time alone keeps its day, and "No date" is offered to take it away. What is no date is returned as typed, with why.

Example:

```scheme
(%agenda-dates "6pm monday" "2026-12-12" "")
```

## `%agenda-heading-at`

```scheme
(%agenda-heading-at text org line)
```

Return the line, from 0, of the heading that a line of a text is in or is, or -1 if no heading is above it.

Example:

```scheme
(%agenda-heading-at "# A\ntext\n" #f 1)
```

## `%agenda-outline`

```scheme
(%agenda-outline path focus keywords opened closed)
```

Return the headings of a file as an outline around the one at the line focus (from 0): each as its line, level, tier, keyword, title, tags, line of dates, first line of its text, 1 if it is open, how many headings are hidden under it and 1 if it is the focus. The focus and what it is under are open, as the lines of the list opened are, and those of the list closed are not.

Example:

```scheme
(%agenda-outline "/tmp/none.org" 0 "TODO | DONE" (list) (list))
```

## `%agenda-planned`

```scheme
(%agenda-planned path text org line what)
```

Return the scheduled or deadline date (which is what) that the heading at a line, from 0, has, as it is written, or an empty string. The text is that of the file at path, or if path is empty, the text given, which org says is Org's.

Example:

```scheme
(%agenda-planned "" "# A
DEADLINE: <2026-12-14 Mon>
" #f 0 "deadline")
```

## `%agenda-shift`

```scheme
(%agenda-shift date days)
```

Return the date YYYY-MM-DD that is this many days after a date.

Example:

```scheme
(%agenda-shift "2026-12-02" 7)
```

## `%agenda-today`

```scheme
(%agenda-today)
```

Return today's date as YYYY-MM-DD: the day VYNE\_TODAY holds, when it holds one (for checks and tests that need a day that stays), and else the local date.

Example:

```scheme
(%agenda-today)
```

## `%agenda-week`

```scheme
(%agenda-week root files keywords first today warn)
```

Return the agenda of the week of the day first (a date YYYY-MM-DD, or an empty string for today's week) as rows of strings: title (the week's heading, its dates, how many items and the Monday), day (the label and 1 for today), item (the day, the time or kind, the whole path of the file, the line from 0, the keyword, its tier from 0 to 3, the title, the tags, the note, how it is marked and 1 if done), empty (the labels of days with nothing) and nothing. The headings are those of the notes folder root, if it is not empty, and of the files and folders of files, which are separated by commas; keywords is the setting todo-keywords; warn is how many days ahead deadlines are shown.

Example:

```scheme
(%agenda-week "" "" "TODO NEXT | DONE" "2026-12-02" "2026-12-02" 14)
```

## `%agent-cards`

```scheme
(%agent-cards)
```

Return the board cards that agents hold, as rows of the agent's folder, its terminal's tab (empty for an agent panel) and the card's label. Empty where no board is hosted. It asks the board's engine: call it in a task.

Example:

```scheme
(%agent-cards)
```

## `%agent-runs`

```scheme
(%agent-runs)
```

Return the board's agent runs, live ones first, as rows of the run's label, its directory and its state (starting, running, exited, lost or failed). Empty where no board is hosted. It asks the board's engine: call it in a task.

Example:

```scheme
(%agent-runs)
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

## `%ask-another-project`

```scheme
(%ask-another-project cx)
```

Ask for the path of a project that is not among those known.

Example:

```scheme
(lambda () (%ask-another-project cx))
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

## `%ask-project-buffer`

```scheme
(%ask-project-buffer cx root)
```

Ask for a buffer of a project to show, or say there is none.

Example:

```scheme
(lambda () (%ask-project-buffer cx "/tmp"))
```

## `%ask-project-command`

```scheme
(%ask-project-command cx root)
```

Remember a project and ask what to do in it.

Example:

```scheme
(lambda () (%ask-project-command cx "/tmp"))
```

## `%ask-project-directory`

```scheme
(%ask-project-directory cx root)
```

Ask for a directory of a project to list.

Example:

```scheme
(lambda () (%ask-project-directory cx "/tmp"))
```

## `%ask-project-file`

```scheme
(%ask-project-file cx root)
```

Ask for a file of a project to open.

Example:

```scheme
(lambda () (%ask-project-file cx "/tmp"))
```

## `%ask-project-kill`

```scheme
(%ask-project-kill cx root)
```

Ask whether to close a project's buffers.

Example:

```scheme
(lambda () (%ask-project-kill cx "/tmp"))
```

## `%ask-project-path`

```scheme
(%ask-project-path cx root label command directories)
```

Ask for a file or directory of a project, for a command that is given the root as its data.

Example:

```scheme
(lambda () (%ask-project-path cx "/tmp" "Find in " "project-find-file" #f))
```

## `%ask-project-settings`

```scheme
(%ask-project-settings cx root held)
```

Ask whether to apply a project's settings, showing the file.

Example:

```scheme
(lambda () (%ask-project-settings cx "/tmp" "line-numbers off"))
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

Return a theme's face that gives a background colour, with any of "bold", "italic", "underline" and "strikethrough".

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

## `%blame`

```scheme
(%blame tints hash who age pr new card muted info mark)
```

Return the faces of the blame margin (each piece of it over the tint of its group, 1 and 2), of the card under a line, and of the start screen's title, from the colours of a theme.

Example:

```scheme
(%blame (list "#151821" "#1a1f2b") "#ffab7a" "#e4e7ee" "#6f788a" "#74b8ff" "#f2c97d" "#151821" "#6f788a" "#74b8ff" "#6ee7a8")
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

## `%board-call`

```scheme
(%board-call tool args)
```

Call one of the user's board tools (a name starting board.) with a hash of its arguments, and return its answer as JSON text, for a task to give its command, which reads it with %board-read. It waits on the board's engine, so it is an error outside a task; with no board in this editor it is an error too.

Example:

```scheme
(start-task! cx "goals" "board-goals-read" (lambda () (%board-call "board.goals" (hash))))
```

## `%board-link-take`

```scheme
(%board-link-take)
```

Return, once, what the last vyne://board link or vyne board asked for: a list of the project and the goal, either empty, or #f.

Example:

```scheme
(%board-link-take)
```

## `%board-read`

```scheme
(%board-read text)
```

Read a board answer's JSON text as Scheme data: a hash with string keys for an object, a list for an array, and #f for null.

Example:

```scheme
(hash-ref (%board-read "{\"goals\": []}") "goals")
```

## `%board-slug`

```scheme
(%board-slug title)
```

Return the name the board gives a goal of this title: its letters and digits in lower case, joined by dashes.

Example:

```scheme
(%board-slug "Session restore")
```

## `%board-summary`

```scheme
(%board-summary)
```

Return the mode line's count of the board's agents, as the server read it on its last beat: the masters running, the workers running and what needs you.

Example:

```scheme
(%board-summary)
```

## `%bookmark-context`

```scheme
(%bookmark-context cx position)
```

Return what is kept of the text about the line of a position, to find the line by again: the line before, the line and the one after, a line each.

Example:

```scheme
(%bookmark-context cx 0)
```

## `%bookmark-line`

```scheme
(%bookmark-line cx line around)
```

Return the line, counted from one, that a place kept on a line with the text about it, as %bookmark-context gives it, is on now.

Example:

```scheme
(%bookmark-line cx 1 "")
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

## `%buffer-place`

```scheme
(%buffer-place cx name)
```

Return the file of the buffer of a name, or the directory it lists, or #f.

Example:

```scheme
(%buffer-place cx "*scratch*")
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

## `%buffer-symbols`

```scheme
(%buffer-symbols cx data)
```

Return the labelled symbols of the buffer, a language server's if the data holds any and else the grammar's, or #f if it has neither.

Example:

```scheme
(%buffer-symbols cx (list))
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

## `%change-bookmarks!`

```scheme
(%change-bookmarks! directory list gone new)
```

Take from a list of bookmarks kept in a directory those of the names gone and of the names of the new, and put the new first, with no other server changing them meanwhile. Return #f, writing nothing, if that changes nothing.

Example:

```scheme
(lambda () (%change-bookmarks! "/tmp/vyne" "bookmarks" (list) (list (list "a" "/tmp/a" "1" "0" ""))))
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

## `%choose-lens`

```scheme
(%choose-lens cx data)
```

Run the code lens on the cursor's line, or on the line the data names, asking which if there are several.

Example:

```scheme
(%choose-lens cx (list))
```

## `%choose-place`

```scheme
(%choose-place cx command data none)
```

Go to the only place that the data of a language server's answer names, or ask the command to choose among several, or say none.

Example:

```scheme
(%choose-place cx "find-references" (list "places") "No references found")
```

## `%choose-symbol`

```scheme
(%choose-symbol cx answer data)
```

Go to the symbol named by the answer, or ask which of the symbols to go to.

Example:

```scheme
(%choose-symbol cx #f (list))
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

Return the candidates M-x offers: the commands chosen lately first, those of what is off last.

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

## `%comment-lines`

```scheme
(%comment-lines cx)
```

Return the numbers of the lines toggle-comment is for: those the argument counts, those of the region, or those of the cursors.

Example:

```scheme
(%comment-lines cx)
```

## `%comment-sides`

```scheme
(%comment-sides cx)
```

Return what comes before and after the %s of the buffer's comment-string, or #f if it has no comment syntax.

Example:

```scheme
(%comment-sides cx)
```

## `%completion-ask!`

```scheme
(%completion-ask! request word mode)
```

Start a task that asks each completion source and snippet source about a word of a buffer in a major mode.

Example:

```scheme
(%completion-ask! 0 "ab" "text-mode")
```

## `%completion-source-names`

```scheme
(%completion-source-names)
```

The names of those completion sources, in the order first defined.

Example:

```scheme
(length %completion-source-names)
```

## `%completion-sources`

```scheme
(%completion-sources)
```

The procedures of the completion sources scripts have defined, by name.

Example:

```scheme
(hash-keys->list %completion-sources)
```

## `%debug-connect!`

```scheme
(%debug-connect! cx name adapter host port project request arguments)
```

As %debug-launch!, but connect to an adapter already listening on a host and port over TCP.

Example:

```scheme
(lambda (cx) (%debug-connect! cx "app" "dart" "127.0.0.1" 4711 "/tmp" "attach" "{}"))
```

## `%debug-launch!`

```scheme
(%debug-launch! cx name adapter command project request arguments)
```

After the command ends, run a debug adapter's command in the project's directory, talk to it on its standard input and output, and send it request, "launch" or "attach", with these arguments in JSON. Return the new session's number. Use debug-start!, which finds the adapter by name.

Example:

```scheme
(lambda (cx) (%debug-launch! cx "app" "lldb" (list "lldb-dap") "/tmp" "launch" "{}"))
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

## `%declare-completion-source!`

```scheme
(%declare-completion-source!)
```

Tell the core that there is a source of completions to ask: see define-completion-source!.

Example:

```scheme
(%declare-completion-source!)
```

## `%declare-display-rule!`

```scheme
(%declare-display-rule! name kind value places size focus)
```

Give the core a display rule: see display-rule!. The size is empty for none, a percent, or lines or columns and a number.

Example:

```scheme
(%declare-display-rule! "scratch" "name" "*scratch*" (list "this-window") "lines 10" #t)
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

## `%declare-language-server!`

```scheme
(%declare-language-server! name command modes roots files options)
```

Declare a language server: see define-language-server!.

Example:

```scheme
(lambda () (%declare-language-server! "zls" (list "zls") (list (list "zig-mode" "zig")) (list) "" ""))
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

## `%declare-segment!`

```scheme
(%declare-segment! name line right priority)
```

Declare a segment of the "status", "tab" or "workspace" line, at the right end if right is #t.

Example:

```scheme
(lambda () (%declare-segment! "words" "status" #t 5))
```

## `%default-grammar-directory`

```scheme
(%default-grammar-directory)
```

Return where grammars are built unless grammar-directory says otherwise.

Example:

```scheme
(%default-grammar-directory)
```

## `%default-state-directory`

```scheme
(%default-state-directory)
```

Return the directory of Vyne's state, or an empty string.

Example:

```scheme
(%default-state-directory)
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

Declare one of the modes the core puts a session's keys in for a while: minibuffer, isearch, universal-argument or completion. No other name is taken.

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

## `%define-segment!`

```scheme
(%define-segment! function line name side priority procedure)
```

Declare a segment of a line for define-status-segment! and its like. The procedure is a list of one, or empty.

Example:

```scheme
(lambda () (%define-segment! "define-tab-segment!" "tab" "words" 'right 5 (list)))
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

## `%diagnostic-line`

```scheme
(%diagnostic-line one)
```

Return a diagnostic on one line: how bad it is and the first line of what it says.

Example:

```scheme
(%diagnostic-line (list 0 1 "error" "no" "" ""))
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

## `%distrust-settings!`

```scheme
(%distrust-settings! directory root)
```

Agree no longer to any settings of a root.

Example:

```scheme
(lambda () (%distrust-settings! "/tmp/vyne" "/tmp"))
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

## `%drop-added-project!`

```scheme
(%drop-added-project! directory root)
```

Take a root out of those added by hand that are kept in a directory.

Example:

```scheme
(lambda () (%drop-added-project! "/tmp/vyne" "/tmp"))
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

## `%expanded`

```scheme
(%expanded cx range)
```

Return a selection grown to the part of the syntax around it.

Example:

```scheme
(%expanded cx (list 0 0))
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

## `%file-there?`

```scheme
(%file-there? path)
```

Return whether there is a file or a directory at a path.

Example:

```scheme
(%file-there? "/nowhere")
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

## `%files-changed!`

```scheme
(%files-changed! cx changes)
```

After files were changed, list again the open listings of their folders, tell the language servers of it and have bookmarks follow those renamed.

Example:

```scheme
(%files-changed! cx (take-file-changes))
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

## `%follow-bookmarks!`

```scheme
(%follow-bookmarks! directory changes)
```

Have the bookmarks of every list kept in a directory follow files renamed, and those in a directory renamed. Each change is a list of the path that was and the path that is, either empty, as take-file-changes returns them.

Example:

```scheme
(%follow-bookmarks! "" (list (list "/tmp/a" "/tmp/b")))
```

## `%follow-link!`

```scheme
(%follow-link! cx)
```

Run the command of the link at the cursor after the command ends, if it is on one that set-linked-text! wrote.

Example:

```scheme
(%follow-link! cx)
```

## `%fore`

```scheme
(%fore name colour attribute ...)
```

Return a theme's face that gives a foreground colour, with any of "bold", "italic", "underline" and "strikethrough".

Example:

```scheme
(%fore "text" "#ffffff" "bold")
```

## `%forge-test-token!`

```scheme
(%forge-test-token! token)
```

Keep a token in memory for tests of the forge, which uses it only for a server on this machine (the base of forge-review) and never touches gh or the keychain then.

Example:

```scheme
(%forge-test-token! "test")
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

## `%form-reached!`

```scheme
(%form-reached! number)
```

Note that the form of this number, counted from 0, of the user's file being run has begun, so that one that fails can be named.

Example:

```scheme
(lambda () (%form-reached! 0))
```

## `%forward-server-requests!`

```scheme
(%forward-server-requests! name notification partner command reply)
```

Have another server answer what a declared one cannot: see forward-server-requests!.

Example:

```scheme
(lambda () (%forward-server-requests! "vue" "x/request" "typescript-vue" "run" "x/response"))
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

## `%git-directory`

```scheme
(%git-directory path)
```

Return where the repository the directory at a full path is in keeps itself, or #f if it is in none.

Example:

```scheme
(%git-directory "/home/ada/work")
```

## `%go-to-found`

```scheme
(%go-to-found cx place)
```

Go to a place a language server named, opening a library's file read-only if read-only-libraries says so.

Example:

```scheme
(%go-to-found cx (list "/etc/hosts" 1 0))
```

## `%go-to-place`

```scheme
(%go-to-place cx place)
```

Go to a place, a list of a path, line and column, keeping where the cursor was for go-back.

Example:

```scheme
(%go-to-place cx (list "/etc/hosts" 1 0))
```

## `%going`

```scheme
(%going question command none)
```

Return what a command does that asks a language server for places, goes to the only one and has one chosen of several. None is said if there is none.

Example:

```scheme
(%going "definition" "go-to-definition" "No definition found")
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

## `%grammar-directory`

```scheme
(%grammar-directory)
```

Return where grammars of your own are built.

Example:

```scheme
(%grammar-directory)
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

## `%health-facts`

```scheme
(%health-facts servers choices)
```

Return the rows that vyne health and language-health are written from, given what language-servers and language-server-choices say.

Example:

```scheme
(%health-facts (list) (list))
```

## `%health-grammar-names`

```scheme
(%health-grammar-names asked declared)
```

Return the names of the grammars the modes ask for and of those declared, each once.

Example:

```scheme
(%health-grammar-names (list "c") (list "zig"))
```

## `%health-report`

```scheme
(%health-report rows)
```

Return the text of language-health for the rows %health-facts gives, looking for each program.

Example:

```scheme
(%health-report (list))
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

## `%here`

```scheme
(%here cx)
```

Return where the cursor is: the buffer's path or #f, the line counted from one and the bytes into it.

Example:

```scheme
(%here cx)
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

## `%http-auth-begin`

```scheme
(%http-auth-begin text environment-file environment id)
```

Begin signing in to an auth of Security.Auth in http-client.env.json, with no network: return ("fetch") to call %http-auth-fetch in a task, ("browser" address) once a listener on 127.0.0.1 waits for the browser to come back from the address, ("device") to call %http-auth-device-start in a task, or ("error" why).

Example:

```scheme
(%http-auth-begin "GET /" "/tmp/http-client.env.json" "dev" "api")
```

## `%http-auth-device-poll`

```scheme
(%http-auth-device-poll text environment-file environment id)
```

In a task, ask the Token URL for the device's token until it is given, refused or five minutes have gone, and keep it in memory. Return ("ok") or ("error" why).

Example:

```scheme
(%http-auth-device-poll "GET /" "/tmp/http-client.env.json" "dev" "api")
```

## `%http-auth-device-start`

```scheme
(%http-auth-device-start text environment-file environment id)
```

In a task, ask the Device Auth URL for a code to sign in with on another device. Return ("code" user-code address) or ("error" why).

Example:

```scheme
(%http-auth-device-start "GET /" "/tmp/http-client.env.json" "dev" "api")
```

## `%http-auth-fetch`

```scheme
(%http-auth-fetch text environment-file environment id)
```

In a task, ask for the token of an auth of Security.Auth in http-client.env.json, by its refresh token if one is kept, else by its Grant Type (Client Credentials or Password), and keep it in memory. Return ("ok"), ("again") if a refresh token was refused and dropped, or ("error" why).

Example:

```scheme
(%http-auth-fetch "GET {{$auth.token(\"api\")}}" "/tmp/http-client.env.json" "dev" "api")
```

## `%http-auth-forget`

```scheme
(%http-auth-forget)
```

Forget every OAuth token kept in memory; return how many there were.

Example:

```scheme
(%http-auth-forget)
```

## `%http-auth-wait`

```scheme
(%http-auth-wait text environment-file environment id)
```

In a task, wait up to five minutes for the browser to come back from signing in by Authorization Code, its state checked, and trade the code (with PKCE's verifier) for a token kept in memory. Return ("ok") or ("error" why).

Example:

```scheme
(%http-auth-wait "GET /" "/tmp/http-client.env.json" "dev" "api")
```

## `%http-create-environment`

```scheme
(%http-create-environment file)
```

Write a sample http-client.env.json, with $shared, dev and prod, at a path unless a file is there: return created, exists, or why it could not be written.

Example:

```scheme
(%http-create-environment "/tmp/http-client.env.json")
```

## `%http-curl`

```scheme
(%http-curl method url headers body)
```

Return a curl command for a request, headers as names and values one after another.

Example:

```scheme
(%http-curl "GET" "http://127.0.0.1/" (list) "")
```

## `%http-environments`

```scheme
(%http-environments file)
```

Return the names of the environments in an http-client.env.json file, without $shared, and of the .env.NAME files beside it but for templates such as .env.example; or an empty list.

Example:

```scheme
(%http-environments "/tmp/http-client.env.json")
```

## `%http-history`

```scheme
(%http-history)
```

Return the history, newest first, as rows of strings: how long ago, name, method, URL as written, status, milliseconds, file, line and the file its response is kept in (or an empty string).

Example:

```scheme
(%http-history)
```

## `%http-keep!`

```scheme
(%http-keep! fields headers secrets)
```

Keep a response in .http-responses beside its file, which has a .gitignore of its own, with the secrets masked and at most 200 kept: fields are the directory, file, line, name, method, URL as written, status, milliseconds, size, kind and body as shown; headers their names and values one after another. Return the kept file, or an empty string.

Example:

```scheme
(%http-keep! (list "/tmp" "/tmp/a.http" "1" "" "GET" "{{host}}/" "200" "5" "2" "text" "ok") (list) (list))
```

## `%http-kept`

```scheme
(%http-kept file)
```

Return a kept response: its name, method, URL as written, file and line, then as %http-send returns one (ok, status, milliseconds, size, kind, body and the headers); or an empty list if it cannot be read.

Example:

```scheme
(%http-kept "/tmp/.http-responses/1-000-GET.200.json")
```

## `%http-mask`

```scheme
(%http-mask text secrets)
```

Return a text with each of the secrets in it replaced by four dots.

Example:

```scheme
(%http-mask "Bearer abcd1234" (list "abcd1234"))
```

## `%http-private-header?`

```scheme
(%http-private-header? name)
```

Return whether the value of a header of this name is never shown without being asked for.

Example:

```scheme
(%http-private-header? "Authorization")
```

## `%http-remember!`

```scheme
(%http-remember! name method url status milliseconds file line kept)
```

Add a request to the history in the state directory, with the file its response is kept in (or an empty string): never a header, a body, the URL's query or a variable's value.

Example:

```scheme
(%http-remember! "" "GET" "{{host}}/a" "200" "5" "/tmp/a.http" 1 "")
```

## `%http-requests`

```scheme
(%http-requests text)
```

Return the requests of an .http file's text, each as the strings name, method, URL as written, the first and last line of its block and the line of its request line, from 0.

Example:

```scheme
(%http-requests "GET http://127.0.0.1/")
```

## `%http-resolve`

```scheme
(%http-resolve text line environment-file environment)
```

Return the request whose block holds a line, with its variables filled in, as three lists of strings: the name, method, URL, body and URL as written; the names and values of the headers one after another; and the secrets (values of the environment, and of Authorization, Cookie and Proxy-Authorization headers) to mask. A failure is one list, error and its reason, such as which variable has no value.

Example:

```scheme
(%http-resolve "GET http://127.0.0.1/" 0 "" "")
```

## `%http-save`

```scheme
(%http-save path overwrite)
```

Write the last response's bytes to a file, and return exists if one is there and overwrite is #f, else a sentence saying what was done.

Example:

```scheme
(%http-save "/tmp/body.json" #f)
```

## `%http-send`

```scheme
(%http-send method url headers body seconds directory)
```

Send a request as http-request does, in a task, and return strings: ok, the status, the milliseconds, the body's size in bytes, json, text or binary, the body as it is shown (a JSON one laid out), and each header's name and value. A body line \< ./file is the file's bytes, read from the directory; a multipart form's lines end in CRLF, and a urlencoded form's are joined and encoded. The bytes are kept for %http-save.

Example:

```scheme
(lambda () (%http-send "GET" "http://127.0.0.1:8080/" (list) "" 30 "/tmp"))
```

## `%http-set-variable`

```scheme
(%http-set-variable file environment name value overwrite)
```

Set a variable in a .env file (environment an empty string) or in an environment of a JSON file, making it if missing and keeping the rest as it is written: return done, exists if it has a value and overwrite is #f, or why it was not written.

Example:

```scheme
(%http-set-variable "/tmp/.env" "" "token" "abc" #f)
```

## `%http-value-on-line`

```scheme
(%http-value-on-line line)
```

Return the value a line of an .http file offers to be made a variable (a header's, the token alone after Bearer or Basic, or an @name = value's), as its start and end in the line's bytes and a name to suggest; or an empty list.

Example:

```scheme
(%http-value-on-line "X-Key: abc")
```

## `%http-variable-name?`

```scheme
(%http-variable-name? name)
```

Return whether a text can name a variable of an .http file: letters, digits, \_, - and ., and not empty.

Example:

```scheme
(%http-variable-name? "api_key")
```

## `%http-variable-targets`

```scheme
(%http-variable-targets file)
```

Return where a variable can be added beside a file of requests, given the path of its http-client.env.json: rows of what to offer, the file, and the JSON environment (an empty string for a .env file).

Example:

```scheme
(%http-variable-targets "/tmp/http-client.env.json")
```

## `%in-completion`

```scheme
(%in-completion name description example keys)
```

Define one of the commands of the list of completions, which a Rust helper of its name runs, and bind it to keys there.

Example:

```scheme
(%in-completion "completion-close" "Stop offering completions." "a b c SPC a b C-g" (list "C-g"))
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

## `%in-order`

```scheme
(%in-order pair)
```

Return a pair of positions with the earlier one first.

Example:

```scheme
(%in-order (list 5 2))
```

## `%in-project`

```scheme
(%in-project cx procedure)
```

Call a procedure with the context and the current project's root, or say there is no project.

Example:

```scheme
(lambda () (%in-project cx %ask-project-file))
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

## `%indentation-length`

```scheme
(%indentation-length text)
```

Return how many characters of white space a text begins with.

Example:

```scheme
(%indentation-length "  a")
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

## `%install-beside`

```scheme
(%install-beside cx name source)
```

Build a grammar from its source in a task, which says when it is there.

Example:

```scheme
(lambda () (%install-beside cx "zig" (list "/tmp/tree-sitter-zig" "" "")))
```

## `%install-grammar!`

```scheme
(%install-grammar! directory name from revision subdirectory)
```

Fetch, compile and load a grammar, which takes as long as git and the compiler do: see install-grammar.

Example:

```scheme
(lambda () (%install-grammar! "/tmp/grammars" "zig" "/tmp/tree-sitter-zig" "" ""))
```

## `%install-wanted-grammars`

```scheme
(%install-wanted-grammars cx)
```

Build the declared grammars that have not been built, each once.

Example:

```scheme
(%install-wanted-grammars cx)
```

## `%join-cursors!`

```scheme
(%join-cursors! cx contexts)
```

Do what was done in the contexts %split-cursors gave: every edit, as one change, with every selection, what was killed as a piece each, and of the rest what was done in the main selection's. Where two would change the same text, the first does.

Example:

```scheme
(%join-cursors! cx (%split-cursors cx))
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

## `%keep-projects!`

```scheme
(%keep-projects! directory roots)
```

Keep these roots in a directory, in place of those kept there.

Example:

```scheme
(lambda () (%keep-projects! "/tmp/vyne" (list "/tmp")))
```

## `%kept-bookmarks`

```scheme
(%kept-bookmarks directory list)
```

Return the bookmarks of a list kept in a directory, each a name, a path, a line, the bytes into it and the text that was about the line.

Example:

```scheme
(%kept-bookmarks "" "bookmarks")
```

## `%kept-projects`

```scheme
(%kept-projects directory)
```

Return the roots kept in a directory, in order; none for a directory that is not a whole path.

Example:

```scheme
(%kept-projects "")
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

## `%kill-choices`

```scheme
(%kill-choices texts)
```

Return a prompt's candidates for some killed texts, each numbered, on one line, with the whole text as its preview.

Example:

```scheme
(%kill-choices (list "one" "two"))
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

## `%kill-whole`

```scheme
(%kill-whole cx back)
```

Return the whole of the kill so many before the latest, as one string.

Example:

```scheme
(lambda (cx) (%kill-whole cx 0))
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

## `%known-candidates`

```scheme
(%known-candidates known)
```

Return the known projects as a prompt's candidates.

Example:

```scheme
(%known-candidates (list "/tmp"))
```

## `%labelled-symbols`

```scheme
(%labelled-symbols symbols)
```

Return each symbol with the text that offers it in imenu.

Example:

```scheme
(%labelled-symbols (list))
```

## `%language-mode`

```scheme
(%language-mode name title grammar comment files)
```

Define the major mode of a language, with its grammar, how its comments are written and the names of its files.

Example:

```scheme
(%language-mode "sql-mode" "SQL" "" "-- %s" (list "*.sql"))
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

## `%lines-between`

```scheme
(%lines-between first last)
```

Return the numbers of the lines from the first to the last.

Example:

```scheme
(%lines-between 0 2)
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

## `%linked-parts`

```scheme
(%linked-parts page)
```

Return the text and links of a page of help, as parts for set-linked-text!.

Example:

```scheme
(%linked-parts (%link "undo"))
```

## `%lint-lines`

```scheme
(%lint-lines pattern printed)
```

Return, for each line of what a linter printed that a regular expression fits, the line of the output from zero and the expression's first four groups.

Example:

```scheme
(%lint-lines "^(\\d+):(\\d+): (\\w+): (.*)$" "1:2: warning: odd")
```

## `%load-built-grammar!`

```scheme
(%load-built-grammar! directory name from revision subdirectory)
```

Load the grammar built before under a directory from this source, and return whether there was one: see grammar-source!.

Example:

```scheme
(lambda () (%load-built-grammar! "/tmp/grammars" "zig" "/tmp/tree-sitter-zig" "" ""))
```

## `%load-grammar!`

```scheme
(%load-grammar! name library queries symbol)
```

Load a grammar from a compiled library: see load-grammar!.

Example:

```scheme
(lambda () (%load-grammar! "zig" "/tmp/zig.dylib" "/tmp/queries" ""))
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

## `%loose-json`

```scheme
(%loose-json path)
```

Return the text of the file at a path with comments and commas before a closing bracket taken out, as VS Code's launch.json allows them, or #f if it cannot be read.

Example:

```scheme
(%loose-json "/nowhere/launch.json")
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

## `%marked-root`

```scheme
(%marked-root path markers added)
```

Return the nearest directory, from an absolute path up, that version control or a .vyne-project file is in or that is among the roots added, or else that holds one of the markers, or #f.

Example:

```scheme
(%marked-root "/home/ada/notes.txt" (list "Cargo.toml") (list))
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

## `%merged-lines`

```scheme
(%merged-lines pairs)
```

Return pairs of a first and a last line in order, with those that share a line made one.

Example:

```scheme
(%merged-lines (list (list 4 6) (list 0 2) (list 2 3)))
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

## `%new-listing!`

```scheme
(%new-listing!)
```

Return a number for a listing of a project that is yet to be made.

Example:

```scheme
(%new-listing!)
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

## `%no-symbols`

```scheme
(%no-symbols data)
```

Return why a buffer has no symbols to choose among, given what a language server answered.

Example:

```scheme
(%no-symbols (list "failed" "no language server is running"))
```

## `%note-origin!`

```scheme
(%note-origin! kind name)
```

Keep who declared a mode, server, debugger or grammar: vyne, helix or yours, as %origin then says.

Example:

```scheme
(%note-origin! "server" "zls")
```

## `%notes-backlinks`

```scheme
(%notes-backlinks root path width)
```

Return the notes that link to a note, each as the path, the title, the line counted from one, and the words about the link in the line that links, at most width characters: what is before it, the words it shows and what is after, with … where the line is cut.

Example:

```scheme
(%notes-backlinks "/home/ada/notes" "Plan.md" 30)
```

## `%notes-bytes`

```scheme
(%notes-bytes text)
```

Return how many bytes a text takes, which positions in a buffer count.

Example:

```scheme
(%notes-bytes "é")
```

## `%notes-candidates`

```scheme
(%notes-candidates root typed)
```

Return the notes of a folder for a prompt whose title or alias holds every word typed: a list of it and the path within the folder, for each, and last the name typed, as a new note, if no note has it.

Example:

```scheme
(%notes-candidates "/home/ada/notes" "pla")
```

## `%notes-find`

```scheme
(%notes-find root name)
```

Return the whole path of the note a link's name stands for (its file's name, a path in the folder, or an alias, capitals not counting), or an empty string. A name not found is looked for again after the folder is walked.

Example:

```scheme
(%notes-find "/home/ada/notes" "Plan")
```

## `%notes-folder`

```scheme
(%notes-folder setting)
```

Return the whole path of the folder a notes-directory setting names, or an empty string if it names none.

Example:

```scheme
(%notes-folder "~/notes")
```

## `%notes-heading-line`

```scheme
(%notes-heading-line root path heading)
```

Return the line, counted from zero, of a heading of a note, or -1 if it has none of the name.

Example:

```scheme
(%notes-heading-line "/home/ada/notes" "Plan.md" "Goals")
```

## `%notes-join`

```scheme
(%notes-join directory link)
```

Return the whole path of the file a link names from a directory, with . and .. worked out, or an empty string if there is no such file.

Example:

```scheme
(%notes-join "/home/ada/notes" "../other.md")
```

## `%notes-link-at`

```scheme
(%notes-link-at line column)
```

Return what a line links to at a column, in bytes: the list wiki, the note named and its heading (empty for none), or file, the path as written and the heading, for \[text](file.md); an empty list if there is no link there.

Example:

```scheme
(%notes-link-at "see [[Plan]]" 6)
```

## `%notes-link-name`

```scheme
(%notes-link-name root path)
```

Return what a link to a note is written with: its file's name, or its path in the folder if another note has the name.

Example:

```scheme
(%notes-link-name "/home/ada/notes" "Plan.md")
```

## `%notes-make!`

```scheme
(%notes-make! root name)
```

Make the note of a name in the folder, with # and the name as its first line, unless there is one, and return its whole path. A name that is not one a note can have, such as one with .. in it, is an error.

Example:

```scheme
(%notes-make! "/tmp/vyne-notes-example" "Plan")
```

## `%notes-pick`

```scheme
(%notes-pick root answer)
```

Return the path within the folder of the note that an answer of the prompt of %notes-candidates names, or an empty string if it names none.

Example:

```scheme
(%notes-pick "/home/ada/notes" "Plan")
```

## `%notes-rebuild!`

```scheme
(%notes-rebuild! root)
```

Throw the index of a notes folder away, in memory and in the state directory, build it again from the files and return how many notes there are. Call it in a task.

Example:

```scheme
(lambda () (%notes-rebuild! "/home/ada/notes"))
```

## `%notes-refresh!`

```scheme
(%notes-refresh! root age)
```

Walk the notes folder and read again the notes that changed, unless that was done within age seconds, and return how many notes there are. The first call of a run reads the index kept in the state directory, or builds it. Call it in a task.

Example:

```scheme
(lambda () (%notes-refresh! "/home/ada/notes" 2))
```

## `%notes-relative`

```scheme
(%notes-relative root path)
```

Return a Markdown file's path within a notes folder, or an empty string if it is not in it.

Example:

```scheme
(%notes-relative "/home/ada/notes" "/home/ada/notes/Plan.md")
```

## `%notes-take-changed!`

```scheme
(%notes-take-changed! root)
```

Return whether the following of the folder root has brought its index up to date since this was last called for it.

Example:

```scheme
(%notes-take-changed! "/home/ada/notes")
```

## `%notes-title`

```scheme
(%notes-title root path)
```

Return the title of a note, or an empty string if the index has none of the path.

Example:

```scheme
(%notes-title "/home/ada/notes" "Plan.md")
```

## `%notes-watch!`

```scheme
(%notes-watch! root)
```

Follow the notes folder, so that notes changed by other programs are read into the index at once, and stop following another; return whether the folder is followed. A folder that is followed already is left alone.

Example:

```scheme
(%notes-watch! "/home/ada/notes")
```

## `%off?`

```scheme
(%off? cx command)
```

Return whether a command, given as command-list gives it, is of a way of editing that is off.

Example:

```scheme
(%off? cx (list "evil-comment" "Comment."))
```

## `%offer-candidate`

```scheme
(%offer-candidate offer)
```

Return the candidate a menu lists an offer of a language server as: under a heading for its kind, with its note.

Example:

```scheme
(%offer-candidate (list "Fix it" 3 "fix" "preferred"))
```

## `%offers`

```scheme
(%offers strings)
```

Return what is offered in the strings of a language server's answer, each a list of its title, number, kind and note.

Example:

```scheme
(%offers (list "3" "Fix it" "fix" "preferred"))
```

## `%open-menu!`

```scheme
(%open-menu! cx command title entries data)
```

Show a menu when the command ends: see define-menu. Each entry is a list of six strings: the heading it is under, its keys, its description, a value shown after that, anything if it is set or an empty string, and the note of an entry that destroys something (empty for the others). Choosing an entry closes the menu and runs the command named, whose command-data is the keys followed by the data.

Example:

```scheme
(%open-menu! cx "help-menu" "Title" (list (list "Group" "a" "An entry" "" "" "")) (list))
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

## `%open-place-typed!`

```scheme
(%open-place-typed! cx text)
```

Open the remote name that a place typed stands for (ssh:user@host\[:port], remote:NAME, or a file prompt's /ssh:user@host), in that machine's workspace (made the first time and named after the host kept, else user@host), or say why it names no machine, and return #t; return #f for any other text, which is a name of its own. M-x, find-file and project-switch-project use it.

Example:

```scheme
(%open-place-typed! cx "/tmp/not-a-machine")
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

## `%outside-grant`

```scheme
(%outside-grant name permissions)
```

Return a list of token and the new token of a grant of the permissions, written as read edit run eval, to the program of the name, or of error and why not.

Example:

```scheme
(%outside-grant "agent" "read")
```

## `%outside-grants`

```scheme
(%outside-grants)
```

Return the programs granted access, each a list of its name and its permissions.

Example:

```scheme
(%outside-grants)
```

## `%outside-revoke`

```scheme
(%outside-revoke name)
```

Return what came of taking back the access of the program of the name.

Example:

```scheme
(%outside-revoke "agent")
```

## `%package-fetch!`

```scheme
(%package-fetch! name address track commit)
```

Fetch a package into the store: the commit given, else the newest of the branch or tag, else of the default branch, with - for none of either. Return the commit followed by each requirement as a name, an address and a branch. Nothing of the package is run. It can take minutes: call it in a task.

Example:

```scheme
(lambda () (%package-fetch! "words" "https://example.com/words.git" "-" "-"))
```

## `%package-loading!`

```scheme
(%package-loading! name)
```

Say which package's file is being loaded, so that what it adds with define-command and add-hook! is noted, or #f for none.

Example:

```scheme
(%package-loading! #f)
```

## `%package-lock`

```scheme
(%package-lock)
```

Return the lines of packages.lock, each as a list of the name, on or off, the commit, the address and the branch or tag followed, with - for none. Empty where no packages are kept.

Example:

```scheme
(%package-lock)
```

## `%package-needing`

```scheme
(%package-needing name status)
```

Return the names of the packages that are on and require the one of a name, given what %package-status returns.

Example:

```scheme
(%package-needing "words" (%package-status))
```

## `%package-note!`

```scheme
(%package-note! undo)
```

While a package loads, keep a procedure of no arguments that takes back something it added. Otherwise do nothing.

Example:

```scheme
(%package-note! (lambda () #f))
```

## `%package-rollback!`

```scheme
(%package-rollback!)
```

Put packages.lock back as it was before its last change and keep what it held. Return #f if there is nothing to go back to.

Example:

```scheme
(lambda () (%package-rollback!))
```

## `%package-safe?`

```scheme
(%package-safe?)
```

Return whether this is a safe start, in which no package is loaded.

Example:

```scheme
(%package-safe?)
```

## `%package-status`

```scheme
(%package-status)
```

As %package-lock, with the packages that come with Vyne, and for each also how it stands and then the names it requires.

Example:

```scheme
(%package-status)
```

## `%package-take-back!`

```scheme
(%package-take-back! name)
```

Take back the commands and hooks the package of a name added, the latest first.

Example:

```scheme
(%package-take-back! "words")
```

## `%package-updates`

```scheme
(%package-updates)
```

Fetch the branch or tag each locked package with an address follows, and return a line for each that has a newer commit, "update", the name and the commit, or that wants another API than this Vyne has, "blocked", the name and why. Nothing of a package is run. It can take minutes: call it in a task.

Example:

```scheme
(lambda () (%package-updates))
```

## `%package-when`

```scheme
(%package-when)
```

Return what to say of when a change to packages.lock takes effect: nothing, or in safe start that it is at the next normal start.

Example:

```scheme
(%package-when)
```

## `%package-write-lock!`

```scheme
(%package-write-lock! rows)
```

Write packages.lock to hold the rows given, each as %package-lock returns them, keeping what it held for %package-rollback!, and remove the checkouts neither names. Writing what it holds already changes nothing.

Example:

```scheme
(lambda () (%package-write-lock! (%package-lock)))
```

## `%packages-loaded`

```scheme
(%packages-loaded)
```

Return the names of the packages loaded: see loaded-packages.

Example:

```scheme
(%packages-loaded)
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

## `%place-label`

```scheme
(%place-label cx place)
```

Return what a place is offered as.

Example:

```scheme
(%place-label cx (list "/etc/hosts" 1 0 "x"))
```

## `%place-labels`

```scheme
(%place-labels cx places)
```

Return what each place is offered as when one of several is to be gone to: where it is, then what it reads there, the lines begun at one column.

Example:

```scheme
(%place-labels cx (list (list "/etc/hosts" 1 0 "x")))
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

## `%place-where`

```scheme
(%place-where cx place)
```

Return where a place is, from the project's root if it is under that, with its line and column.

Example:

```scheme
(%place-where cx (list "/etc/hosts" 1 0 "x"))
```

## `%places`

```scheme
(%places strings)
```

Return the places in the strings of a language server's answer, each a list of path, line, column and what the line reads.

Example:

```scheme
(%places (list "/etc/hosts" "1" "0" "x"))
```

## `%popup-to`

```scheme
(%popup-to name place where key)
```

Define the command that has the popup come up in a place, and bind it.

Example:

```scheme
(lambda () (%popup-to "popup-to-left" "left" "at the left edge" "C-x w H"))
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

## `%project-candidates`

```scheme
(%project-candidates found kind)
```

Return what %project-matches found as a prompt's candidates of a kind, the first saying if not all are shown.

Example:

```scheme
(%project-candidates (list (list "a") 2 #f) "file")
```

## `%project-check-settings!`

```scheme
(%project-check-settings! cx root again)
```

Bring a project's settings to what its file holds, asking first unless that has been agreed to; with again true, ask about what was declined too.

Example:

```scheme
(%project-check-settings! cx "/nowhere" #f)
```

## `%project-data`

```scheme
(%project-data directory root name)
```

Return the text kept for a project under a name in the state directory, or #f.

Example:

```scheme
(%project-data "/tmp" "/p" "a")
```

## `%project-data-drop!`

```scheme
(%project-data-drop! directory root)
```

Take away everything kept for a project.

Example:

```scheme
(%project-data-drop! "/tmp" "/p")
```

## `%project-data-keys`

```scheme
(%project-data-keys directory root)
```

Return the names kept for a project in the state directory.

Example:

```scheme
(%project-data-keys "/tmp" "/p")
```

## `%project-data-remove!`

```scheme
(%project-data-remove! directory root name)
```

Take away what is kept for a project under a name.

Example:

```scheme
(%project-data-remove! "/tmp" "/p" "a")
```

## `%project-data-set!`

```scheme
(%project-data-set! directory root name text)
```

Keep text for a project under a name in the state directory.

Example:

```scheme
(%project-data-set! "/tmp" "/p" "a" "b")
```

## `%project-entry`

```scheme
(%project-entry entries name)
```

Return the one of a list of lists that begins with a name, or #f.

Example:

```scheme
(%project-entry (list (list "a" 1)) "a")
```

## `%project-file-opened`

```scheme
(%project-file-opened cx)
```

Remember the project of the file just opened and bring its settings.

Example:

```scheme
(lambda () (%project-file-opened cx))
```

## `%project-grep`

```scheme
(%project-grep root text options limit)
```

Search the files of the project at a root for a text at once, as project-search! does, for up to limit matches or what is found in 400 milliseconds, and return them as lists of strings: the file's path from the root, its line counted from one, the bytes into the line that the match starts and ends at, and the line. Open buffers are not searched. For a prompt's source, which has no command to ask beside.

Example:

```scheme
(lambda () (%project-grep "/home/ada/work" "TODO" (list) 50))
```

## `%project-key`

```scheme
(%project-key root)
```

Return a root as the key of what is kept for the project: without a / at its end.

Example:

```scheme
(%project-key "/p/")
```

## `%project-kill`

```scheme
(%project-kill cx root)
```

Close a project's buffers, keeping those with unsaved changes.

Example:

```scheme
(lambda () (%project-kill cx "/tmp"))
```

## `%project-markers`

```scheme
(%project-markers)
```

Return the names the project-markers setting holds.

Example:

```scheme
(%project-markers)
```

## `%project-matches`

```scheme
(%project-matches number root directories input style limit)
```

Return up to limit of a project's files, or its directories if so asked, that match an input in a style, then how many match and whether there were files not listed. The project is listed the first time its number is asked.

Example:

```scheme
(lambda () (%project-matches (%new-listing!) "/home/ada/work" #f "" "words" 10))
```

## `%project-path`

```scheme
(%project-path root name)
```

Return the path of a name within a directory; a whole path is itself.

Example:

```scheme
(%project-path "/tmp" "notes.txt")
```

## `%project-place`

```scheme
(%project-place cx answer)
```

Return the place that a symbol found in the project reads as, a list of its path, line and column, or #f if the text does not read as one.

Example:

```scheme
(%project-place cx "main  src/a.rs:3:4")
```

## `%project-set!`

```scheme
(%project-set! cx root name value)
```

Give a setting a value in a project's files, and return whether it could be, saying why not.

Example:

```scheme
(lambda () (%project-set! cx "/tmp" "line-numbers" "off"))
```

## `%project-settings-answered`

```scheme
(%project-settings-answered cx answer root held)
```

Act on the answer to whether to apply a project's settings.

Example:

```scheme
(%project-settings-answered cx "no" "/tmp" "")
```

## `%project-settings-apply!`

```scheme
(%project-settings-apply! cx root held)
```

Give the settings a settings file's text names to the files of a root, in place of those it gave before.

Example:

```scheme
(lambda () (%project-settings-apply! cx "/tmp" "line-numbers off"))
```

## `%project-settings-drop!`

```scheme
(%project-settings-drop! root)
```

Take back the settings a project gave.

Example:

```scheme
(%project-settings-drop! "/nowhere")
```

## `%project-settings-text`

```scheme
(%project-settings-text root)
```

Return what the .vyne-settings file of a root holds, or #f if there is none.

Example:

```scheme
(%project-settings-text "/nowhere")
```

## `%project-show-dired`

```scheme
(%project-show-dired cx root)
```

List a directory, beside the explorer if you are in it.

Example:

```scheme
(lambda () (%project-show-dired cx "/tmp"))
```

## `%project-source`

```scheme
(%project-source cx root directories)
```

Return the source of a prompt for a project's files, or its directories.

Example:

```scheme
(%project-source cx "/home/ada/work" #f)
```

## `%project-state`

```scheme
(%project-state)
```

Return the directory known projects are kept in.

Example:

```scheme
(%project-state)
```

## `%projects-but`

```scheme
(%projects-but root known)
```

Return the roots but for one.

Example:

```scheme
(%projects-but "/tmp" (list "/tmp" "/srv"))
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

## `%prompt-mark-changes!`

```scheme
(%prompt-mark-changes! cx directory)
```

Say beside the candidates of the prompt the same command asks for, which are paths from the directory at this full path, what Git says has changed, once it has said.

Example:

```scheme
(%prompt-mark-changes! cx "/home/ada/work")
```

## `%prompt-search-symbols!`

```scheme
(%prompt-search-symbols! cx)
```

Have the prompt the same command asks for list, after its own candidates, the symbols of the project that a language server of the buffer finds for what is typed. Each reads as its name, two spaces and its path, line and column.

Example:

```scheme
(%prompt-search-symbols! cx)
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

## `%prompt-suggest!`

```scheme
(%prompt-suggest! cx)
```

Let any text answer the prompt the same command asks, as accept-any-input! does, and select none of its candidates until the user moves to one, so that RET gives what is typed even where a candidate matches it.

Example:

```scheme
(begin (prompt! cx "Name: " "take-name" (list "Ada"))
       (%prompt-suggest! cx))
```

## `%put-pieces!`

```scheme
(%put-pieces! cx pieces)
```

Put a piece of text in place of what is selected at each cursor, with the marks where the pieces begin and the cursors after them. There are as many pieces as cursors.

Example:

```scheme
(%put-pieces! cx (list "one"))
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

## `%read-settings`

```scheme
(%read-settings text)
```

Return the settings a settings file's text names, each a list of a name and a value. Nothing in it is evaluated.

Example:

```scheme
(%read-settings "line-numbers off")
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

## `%region-lines`

```scheme
(%region-lines cx)
```

Return the lines of the region as pairs of a first and a last line, or #f if there is none. A line that the region ends at the start of is not one of them.

Example:

```scheme
(%region-lines cx)
```

## `%reload-count`

```scheme
(%reload-count n one many)
```

Say a number with the noun it counts, one for 1 and many for any other: (%reload-count 2 "view" "views") is "2 views". For the message reload-all-views ends with.

Example:

```scheme
(%reload-count 2 "view" "views")
```

## `%reload-here!`

```scheme
(%reload-here! cx)
```

Run the reload command of the buffer the window shows, if its mode has one, and count the view as reloaded.

Example:

```scheme
(%reload-here! cx)
```

## `%reload-message`

```scheme
(%reload-message cx)
```

Say what reload-all-views did, from the counts it kept: the views and files reloaded and the files left because they have unsaved changes.

Example:

```scheme
(%reload-message cx)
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

## `%remote-candidates`

```scheme
(%remote-candidates)
```

Return the hosts kept by name as prompt candidates, remote:NAME with how each is reached.

Example:

```scheme
(%remote-candidates)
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

## `%remove-segment!`

```scheme
(%remove-segment! name)
```

Take a declared segment off its line.

Example:

```scheme
(lambda () (%remove-segment! "words"))
```

## `%rename-bookmark!`

```scheme
(%rename-bookmark! directory list old new)
```

Give a bookmark of a list kept in a directory another name, in its place. Return #f, writing nothing, if there is none of the old name or one of the new.

Example:

```scheme
(lambda () (%rename-bookmark! "/tmp/vyne" "bookmarks" "a" "b"))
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

## `%run-tool`

```scheme
(%run-tool words directory file input seconds)
```

Run a program, without a shell, in a directory with the input given it, ending it and all it started after the seconds, and return its exit code, what it printed and the end of what it complained of, as strings. {file} in a word is the file and the word {edition} the Rust edition there. It waits, so call it in a task or beside typing.

Example:

```scheme
(lambda () (%run-tool (list "cat") "/tmp" "/tmp/a" "text" 5))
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

## `%segment-only!`

```scheme
(%segment-only! name style)
```

Keep one of Vyne's own segments to the status line of one style, "nano" or "classic". A segment a script declares stands in both.

Example:

```scheme
(lambda () (%segment-only! "project" "classic"))
```

## `%segment-text`

```scheme
(%segment-text name procedure cx)
```

Return what the procedure of the segment of a name says, or words that it failed.

Example:

```scheme
(lambda () (%segment-text "words" (lambda (cx) "3 words") cx))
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

## `%selected?`

```scheme
(%selected? cx)
```

Return whether something is selected, or lies between a cursor and a mark that is on.

Example:

```scheme
(%selected? cx)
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
(%set-linked-text! cx name text links follows)
```

As set-buffer-text!, with stretches of the text to be shown as links: each a list of a start and an end, counted in bytes, in order and apart. follows has, for each link, a list of its target and the command that follows it.

Example:

```scheme
(%set-linked-text! cx "*help*" "See undo." (list (list 4 8)) (list (list "undo" "help-follow")))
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

## `%settings-trusted?`

```scheme
(%settings-trusted? directory root held)
```

Whether settings that hold this have been agreed to for the root.

Example:

```scheme
(%settings-trusted? "" "/tmp" "line-numbers off")
```

## `%show-bookmark!`

```scheme
(%show-bookmark! cx line column around)
```

Like show-at-place!, but take the line that now agrees with the text that was about the line, as %bookmark-context gives it.

Example:

```scheme
(begin (open-file! cx "/etc/hosts") (%show-bookmark! cx 2 0 ""))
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

## `%show-place`

```scheme
(%show-place cx place)
```

Show a place, a list of a path, line and column.

Example:

```scheme
(%show-place cx (list "/etc/hosts" 1 0))
```

## `%show-told`

```scheme
(%show-told cx told)
```

Show what a language server says: all of it in the \*documentation\* buffer and its first line below the windows.

Example:

```scheme
(%show-told cx "a function")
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

## `%size-written`

```scheme
(%size-written size)
```

Return a display rule's size as the core reads it: empty for none, a percent, or lines or columns and a number.

Example:

```scheme
(%size-written (list 'lines 10))
```

## `%snippet-candidate`

```scheme
(%snippet-candidate snippet)
```

Turn a snippet, as a source gives it, into the candidate the core takes.

Example:

```scheme
(%snippet-candidate (list "fn" "fn $0"))
```

## `%snippet-source-names`

```scheme
(%snippet-source-names)
```

The names of the snippet sources, in the order first defined.

Example:

```scheme
(length %snippet-source-names)
```

## `%snippet-sources`

```scheme
(%snippet-sources)
```

The procedures of the snippet sources, by name.

Example:

```scheme
(hash-keys->list %snippet-sources)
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

## `%spans?`

```scheme
(%spans? said)
```

Return whether what a segment's procedure said is a list of spans: each a list of a string and perhaps the name of a face.

Example:

```scheme
(%spans? (list (list "3" 'error) (list " words")))
```

## `%spell-add-word!`

```scheme
(%spell-add-word! word)
```

Keep a word in the personal dictionary, a file in the state directory, and accept it in every language.

Example:

```scheme
(lambda () (%spell-add-word! "vyne"))
```

## `%spell-check`

```scheme
(%spell-check language text scopes)
```

Return where the words of a text that the dictionary of a language lacks start and end, as a flat list of positions, counting bytes. Scopes, if not empty, are the starts and ends of the stretches of the text to check, in a flat list. At most 3,000 words are checked. The language is en\_US, which comes with Vyne, or the path of a Hunspell dictionary's .aff or .dic file.

Example:

```scheme
(%spell-check "en_US" "a quik fox" (list))
```

## `%spell-ignore-word!`

```scheme
(%spell-ignore-word! word)
```

Accept a word in every language until Vyne stops.

Example:

```scheme
(lambda () (%spell-ignore-word! "vyne"))
```

## `%spell-suggest`

```scheme
(%spell-suggest language word)
```

Return what a word may have been meant as in the dictionary of a language, best first, at most nine.

Example:

```scheme
(%spell-suggest "en_US" "quik")
```

## `%split-cursors`

```scheme
(%split-cursors cx)
```

Return a context for each selection, in order, in which it is the only one: for running a command written for one cursor at every cursor. %join-cursors! does what was done in them.

Example:

```scheme
(length (%split-cursors cx))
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

## `%symbol-candidate`

```scheme
(%symbol-candidate cx entry grouped)
```

Return the candidate imenu offers for a symbol, narrowed to by its kind, and under a heading of it if grouped.

Example:

```scheme
(%symbol-candidate cx (list "a" (list "a" "fn" 0 0 1 0)) #f)
```

## `%symbol-preview`

```scheme
(%symbol-preview cx symbol)
```

Return the first lines of a symbol and where they begin.

Example:

```scheme
(%symbol-preview cx (list "a" "fn" 0 0 1 0))
```

## `%syntax-capture-motion`

```scheme
(%syntax-capture-motion command backward keys)
```

Define a command that moves between the parts of a chosen name, and bind it.

Example:

```scheme
(lambda () (%syntax-capture-motion "next-part" #f "M-g p"))
```

## `%syntax-go`

```scheme
(%syntax-go cx name backward)
```

Move to the next part of a name, or to the previous one.

Example:

```scheme
(%syntax-go cx "function" #f)
```

## `%syntax-head`

```scheme
(%syntax-head cx)
```

Return where the primary cursor is.

Example:

```scheme
(%syntax-head cx)
```

## `%syntax-motion`

```scheme
(%syntax-motion command name backward keys)
```

Define a command that moves between the parts of a name, and bind it.

Example:

```scheme
(lambda () (%syntax-motion "next-string" "string" #f "M-g s"))
```

## `%syntax-move`

```scheme
(%syntax-move cx position)
```

Move to a position, extending the selection if the mark is active.

Example:

```scheme
(%syntax-move cx 0)
```

## `%syntax-select`

```scheme
(%syntax-select cx name inner)
```

Select the part of a name at the cursor or else the next, or what is within it.

Example:

```scheme
(%syntax-select cx "function" #f)
```

## `%syntax-selecting`

```scheme
(%syntax-selecting name inner keys)
```

Define a command that selects the part of a name, and bind it.

Example:

```scheme
(lambda () (%syntax-selecting "string" #f "M-s a s"))
```

## `%syntax-selecting-named`

```scheme
(%syntax-selecting-named command inner keys)
```

Define a command that selects a part chosen by name, and bind it.

Example:

```scheme
(lambda () (%syntax-selecting-named "select-part" #f "M-s a p"))
```

## `%syntax-symbols`

```scheme
(%syntax-symbols cx)
```

Return the symbols of the buffer, each its name, kind, depth, start, end and where its name begins, or #f without syntax: see imenu.

Example:

```scheme
(%syntax-symbols cx)
```

## `%tags`

```scheme
(%tags directory name)
```

Return the places the nearest tags file at or above a directory gives a name, as lists of strings: the file, its line counted from one and what the line reads. None if there is no tags file.

Example:

```scheme
(%tags "/tmp" "main")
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

## `%terminal-started!`

```scheme
(%terminal-started! name)
```

Note that the buffer of a name holds a terminal, for its row of keys.

Example:

```scheme
(%terminal-started! "*terminal*")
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

## `%to-diagnostic`

```scheme
(%to-diagnostic cx found later?)
```

Go to the first of these diagnostics that is past the cursor as later? has it, or round to the first, and show it.

Example:

```scheme
(%to-diagnostic cx (diagnostics cx) >)
```

## `%toggle-comments`

```scheme
(%toggle-comments cx lines before after)
```

Take the comment off the lines of those numbers if each is one, and otherwise make each one.

Example:

```scheme
(%toggle-comments cx (list 0) ";; " "")
```

## `%told-symbols`

```scheme
(%told-symbols data)
```

Return the symbols in a language server's answer, as %syntax-symbols gives them but each starting where its name does, or none if it is not such an answer.

Example:

```scheme
(%told-symbols (list "symbols" "a" "function" "0" "0" "1" "0"))
```

## `%tool-found?`

```scheme
(%tool-found? program)
```

Return whether a program is on the path, or for a name with a / is a file.

Example:

```scheme
(%tool-found? "sh")
```

## `%tools-trusted?`

```scheme
(%tools-trusted? directory root)
```

Whether the tools a project configures may be run.

Example:

```scheme
(%tools-trusted? "" "/tmp")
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

## `%trust-settings!`

```scheme
(%trust-settings! directory root held)
```

Agree to the settings of a root for as long as its file holds this.

Example:

```scheme
(lambda () (%trust-settings! "/tmp/vyne" "/tmp" "line-numbers off"))
```

## `%trust-tools!`

```scheme
(%trust-tools! directory root trusted)
```

Keep whether the tools a project configures may be run.

Example:

```scheme
(lambda () (%trust-tools! "/tmp/vyne" "/tmp" #t))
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

## `%ui-close!`

```scheme
(%ui-close! cx name)
```

End the surface of a name, once the command ends. Its buffer is closed by ui-close!.

Example:

```scheme
(%ui-close! cx "panel")
```

## `%ui-cursor`

```scheme
(%ui-cursor cx surface model)
```

The key of the row the cursor of a model of a surface was on when the command began, or an empty string.

Example:

```scheme
(%ui-cursor cx "panel" "files")
```

## `%ui-decorate!`

```scheme
(%ui-decorate! cx buffer owner key kind line start end text face command)
```

Draw on a buffer's text, once the command ends: kind is gutter, end, above or range; line counts from zero (not used by range), start and end are byte offsets of a range.

Example:

```scheme
(%ui-decorate! cx "a.rs" "user" "mark" "gutter" 3 0 0 "●" "warning" "")
```

## `%ui-every!`

```scheme
(%ui-every! cx name seconds event)
```

Give the component's handler this event every so many seconds, at least one, while a window shows the surface; zero or less ends it.

Example:

```scheme
(%ui-every! cx "clock" 1 "tick")
```

## `%ui-every-hidden!`

```scheme
(%ui-every-hidden! cx name seconds event)
```

As %ui-every!, but also while no window shows the surface, in the first session then.

Example:

```scheme
(%ui-every-hidden! cx "clock" 1 "tick")
```

## `%ui-failed!`

```scheme
(%ui-failed! cx name why)
```

Say that rendering the surface of a name failed, for this reason: the user is told, and the third failure in a row stops the surface.

Example:

```scheme
(%ui-failed! cx "panel" "no such key")
```

## `%ui-filter!`

```scheme
(%ui-filter! cx name model text)
```

Show only the rows of a model with this text in a cell, in any case; empty shows all. Rust does it, so that a model of many rows is not walked in Scheme.

Example:

```scheme
(%ui-filter! cx "procs" "procs" "vyne")
```

## `%ui-focus!`

```scheme
(%ui-focus! cx surface model)
```

Give the keyboard to the element of a surface that shows a model.

Example:

```scheme
(%ui-focus! cx "panel" "files")
```

## `%ui-focused-kind`

```scheme
(%ui-focused-kind cx)
```

The kind of the element that had the keyboard in the command's buffer when it began, such as tree or button, or an empty string.

Example:

```scheme
(%ui-focused-kind cx)
```

## `%ui-forget-owner!`

```scheme
(%ui-forget-owner! cx owner)
```

Take back the decorations and clickable items of an owner.

Example:

```scheme
(%ui-forget-owner! cx "git")
```

## `%ui-open!`

```scheme
(%ui-open! cx name owner component state tree)
```

Open the surface of a name for an owner (a package, user or vyne), held by the buffer of that name which set-buffer-text! made in the same command, with a state and the tree of elements that the component made of it. The state is kept in Rust.

Example:

```scheme
(%ui-open! cx "panel" "user" "panel" (hash) (text "hi"))
```

## `%ui-popup!`

```scheme
(%ui-popup! cx name above back)
```

Show the surface of a name at the cursor, once the command ends; an empty name takes it away.

Example:

```scheme
(%ui-popup! cx "hover" #f 0)
```

## `%ui-remove-rows!`

```scheme
(%ui-remove-rows! cx name model keys)
```

Take the rows of these keys, and the rows under them, out of the model of a name of the surface of a name.

Example:

```scheme
(%ui-remove-rows! cx "files" "files" (list "a"))
```

## `%ui-rows!`

```scheme
(%ui-rows! cx name model rows add)
```

Fill the model of a name of the surface of a name with rows, each a list of key, parent key (empty for none), text, icon, whether it has children and a face, or with add true add them to the rows there, a row of a key already there taking its place. At most 50,000 rows at a time and a million in all.

Example:

```scheme
(%ui-rows! cx "files" "files" (list (list "a" "" "a")) #f)
```

## `%ui-segment-action!`

```scheme
(%ui-segment-action! cx name owner label)
```

Say a status item can be clicked, under this name for a reader who cannot see it; an empty label says it cannot.

Example:

```scheme
(%ui-segment-action! cx "clock" "user" "Clock")
```

## `%ui-sort!`

```scheme
(%ui-sort! cx name model column descending)
```

Sort the rows of a table by a column, counting from zero; numbers by value, the rest by text, in Rust.

Example:

```scheme
(%ui-sort! cx "procs" "procs" 1 #t)
```

## `%ui-undecorate!`

```scheme
(%ui-undecorate! cx buffer owner key)
```

Take back an owner's decorations of a buffer, those of the key, or all if it is empty.

Example:

```scheme
(%ui-undecorate! cx "a.rs" "user" "")
```

## `%ui-update!`

```scheme
(%ui-update! cx name state tree)
```

Give the open surface of a name a new state and the tree made of it, once the command ends.

Example:

```scheme
(%ui-update! cx "panel" (hash) (text "hi"))
```

## `%ui-view!`

```scheme
(%ui-view! cx surface model cursor open)
```

Set the cursor and the open nodes of a model of a surface, once the command ends.

Example:

```scheme
(%ui-view! cx "panel" "files" "a" (list))
```

## `%unmarked`

```scheme
(%unmarked page)
```

Return a page of help without its marks.

Example:

```scheme
(%unmarked (%link "undo"))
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

## `%with-name`

```scheme
(%with-name cx command label names use)
```

Ask for one of the names, then call a procedure with it.

Example:

```scheme
(%with-name cx "imenu" "Name: " (list "a") (lambda (name) name))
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

## `%without-slash`

```scheme
(%without-slash path)
```

Return a directory's path without a / at its end, but for the root of all.

Example:

```scheme
(%without-slash "/tmp/")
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

## `%workspace-for!`

```scheme
(%workspace-for! cx name root)
```

Go to the workspace whose directory is root, or make one of the name for it, once the command ends. Return #t when one was made.

Example:

```scheme
(%workspace-for! cx "notes" "/tmp/")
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

## `%yank-kill`

```scheme
(%yank-kill cx back)
```

Insert the kill so many before the latest at every cursor.

Example:

```scheme
(%yank-kill cx 0)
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
