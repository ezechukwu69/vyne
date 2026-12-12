<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: modes

## `add-hook!`

```scheme
(add-hook! hook name procedure)
```

Run a procedure, given a command's context, each time a hook runs, in place of one added to it under the same name before. Vyne runs these hooks by itself, and hook-data says what they are about. \<mode>-hook: a window first shows a buffer in which the mode has been turned on. \<mode>-exit-hook: the same once it has been turned off. session-started-hook: a client attaches. buffer-switched-hook: the buffer you are on has changed, whether your window shows another or you have moved to a window or popup that does. buffer-killed-hook: you have killed a buffer. diagnostics-changed-hook: what language servers or linters say is wrong has changed, in a buffer or in a file that is not open: see ask-all-diagnostics!. It runs in every attached session, once however many changes came before it was free. file-opened-hook: a window first shows a file just opened. before-save-hook: before the buffer you are in is saved by a command such as save-buffer, with its edits saved too. file-saved-hook: a buffer has been written to its file, if a window shows it, or else when one next does; a save that hooks ask for runs neither. directory-changed-hook: a directory a buffer watches has changed and a window shows the buffer: see watch-directories!. browser-visited-hook: a web address has been opened in Vyne's browser or the system's, or a page has gone to one, with hook-data giving it. debug-event-hook: a debug adapter sent an event other than output, or its session ended, with the session's number, the event's name ("ended" for the end) and its body as JSON (or why it ended); it runs in the session that last started, focused, asked or stopped it, or another if that one has ended: see debug-request!. The input modes minibuffer, isearch, universal-argument and completion have the two hooks of a mode, run on coming into a prompt, a search, an argument or the completions offered for a word, with the prompt's input as the buffer in a prompt, and after leaving, once no prompt or search is open. A hook of completion's runs as a command does, so keys wait for it. What a procedure does is done as a command's is; if one fails, none of that run's edits happen. status-hook sets the status line: add to it with define-status-segment!. Four more hooks follow typing: text-changed-hook, after the text you look at has changed; cursor-moved-hook, after your cursor has moved, your window has scrolled (the wheel moves no cursor) or it shows another buffer; post-command-hook, after a command you gave has finished, told the last one's name if several have; and idle-hook, once you pause. These run beside typing, which never waits for them, over the text as it was when each run began, one run of a hook at a time. Only their edits and messages are kept, the edits only if the text has not changed since, and those edits set off neither of the first two. A hook that fails three times running, takes more than two seconds or asks for anything else is turned off until it is added to again.

Example:

```scheme
(add-hook! 'scheme-mode-hook 'greet
  (lambda (cx) (message! cx "Scheme")))
```

## `buffer-major-mode`

```scheme
(buffer-major-mode cx id)
```

Return the name of the major mode of the buffer of a number, or #f if it has none or is not open.

Example:

```scheme
(buffer-major-mode cx (buffer-id cx "*scratch*"))
```

## `define-major-mode`

```scheme
(define-major-mode name title description files)
```

Define a major mode, or replace the one of its name, with the command of its name that edits a buffer in it, which is returned. A buffer has one major mode. The title is what the status line shows. The files are patterns: a file's whole name, \* and an ending, or \* for whatever nothing else matches; buffers that match get the mode. Keys bound in the keymap of the mode's name apply in its buffers.

Example:

```scheme
(define-major-mode 'ini-mode "INI" "Edit this buffer as an INI file." (list "*.ini"))
```

## `define-minor-mode`

```scheme
(define-minor-mode name title description)
```

Define a minor mode, or replace the one of its name, with the command of its name that turns it on and off in a buffer, which is returned. Any number can be on in a buffer. The title is what the status line shows. Keys bound in the keymap of the mode's name apply where it is on, before those of modes turned on earlier and of the major mode.

Example:

```scheme
(define-minor-mode 'focus-mode "Focus" "Keep to the task.")
```

## `define-reload!`

```scheme
(define-reload! mode command)
```

Record that buffers of a major mode are read again by a command, which reload-view and reload-all-views then run in such a buffer, as the user would. Defining it again for a mode replaces the command; a package that defines one loses it when it is unloaded.

Example:

```scheme
(define-reload! "dired-mode" "dired-revert")
```

## `file-mode!`

```scheme
(file-mode! pattern mode)
```

Edit files that match a pattern in the major mode of a name, in place of any mode given for the same pattern before. A pattern is a file's whole name, \* and an ending, or \*.

Example:

```scheme
(file-mode! "*.conf" 'text-mode)
```

## `hook-data`

```scheme
(hook-data cx)
```

Return what the hook Vyne is running is about, as a list of strings: for buffer-switched-hook, the name of the buffer you came from, or an empty string if it has gone; for buffer-killed-hook, the buffer's name and then its file's path, or an empty string; for post-command-hook, the name of the last command run; for other hooks, an empty list. Outside a hook of Vyne's it is the empty list.

Example:

```scheme
(hook-data cx)
```

## `major-mode`

```scheme
(major-mode cx)
```

Return the name of the buffer's major mode, or #f if it has none.

Example:

```scheme
(or (major-mode cx) "no mode")
```

## `minor-modes`

```scheme
(minor-modes cx)
```

Return the names of the minor modes on in the buffer, the latest turned on first.

Example:

```scheme
(length (minor-modes cx))
```

## `remove-hook!`

```scheme
(remove-hook! hook name)
```

Stop running what was added to a hook under a name. If there is nothing of that name, nothing happens.

Example:

```scheme
(remove-hook! 'scheme-mode-hook 'greet)
```

## `run-hooks!`

```scheme
(run-hooks! cx hook)
```

Run what has been added to a hook, in the order added. Vyne runs its own hooks by itself; this is for hooks of yours.

Example:

```scheme
(run-hooks! cx 'my-hook)
```

## `set-major-mode!`

```scheme
(set-major-mode! cx name)
```

Edit the buffer in the major mode of a name from when the command returns, and run that mode's hook. The buffer keeps the mode whatever its file is called. A name that is no major mode is told of in the message area.

Example:

```scheme
(set-major-mode! cx 'text-mode)
```

## `set-minor-mode!`

```scheme
(set-minor-mode! cx name on)
```

Turn the minor mode of a name on, or with #f off, in the buffer from when the command returns. Turning one on runs its hook. A name that is no minor mode is told of in the message area.

Example:

```scheme
(begin
  (define-minor-mode 'focus-mode "Focus" "Keep to the task.")
  (set-minor-mode! cx 'focus-mode #t))
```

## `set-minor-mode-of!`

```scheme
(set-minor-mode-of! cx id name on)
```

As set-minor-mode!, in the buffer of a number, whether it is shown or not.

Example:

```scheme
(begin
  (define-minor-mode 'focus-mode "Focus" "Keep to the task.")
  (set-minor-mode-of! cx (buffer-id cx "*scratch*") "focus-mode" #t))
```

## `toggle-minor-mode!`

```scheme
(toggle-minor-mode! cx name)
```

Turn the minor mode of a name on in the buffer if it is off, and off if it is on, as set-minor-mode! does.

Example:

```scheme
(begin
  (define-minor-mode 'focus-mode "Focus" "Keep to the task.")
  (toggle-minor-mode! cx 'focus-mode))
```
