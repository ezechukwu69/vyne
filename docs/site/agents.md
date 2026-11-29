# For AI agents: configuring and extending Vyne

Everything you can configure or build on is listed by the editor itself. Ask it rather than
guessing a name.

```sh
vyne api                  # this guide, then every name there is, one line each
vyne api set-face!        # all about the names that contain a word
vyne api --json           # everything, for a program to read
vyne api --json hook      # the same, for the names that contain a word
```

A function's entry gives how to call it, an example, and under `returns` what it gives
back; with no `returns` it returns nothing.

The listing is made from the version of Vyne you run, without a server and without reading
the user's init file: values are the defaults, and what the user or a package defines is
not in it.

## Where configuration goes

The init file is `~/.config/vyne/init.scm`, or `init.scm` in `VYNE_CONFIG_DIR`, or in
`vyne` under `XDG_CONFIG_HOME`. The server reads it as it starts. To apply changes at once,
open it in Vyne and press `C-c C-b`. If it leaves the editor unusable, start with
`VYNE_NO_INIT=1`.

It is Scheme (Steel). Names can be symbols.

## Settings, faces and themes

```scheme
(set-setting! 'font-size 16)
(set-setting! 'line-numbers 'relative)
(set-setting-for! (list 'mode 'help-mode) 'line-numbers 'off)
(set-face! 'current-line 'background "#202830")
(define-theme 'midnight 'dark
  (list (list 'bg 'background "#000000")
        (list 'text 'foreground "#e0e0e0")))
(set-setting! 'theme-dark 'midnight)
```

## Commands and keys

A command takes its context, `cx`, through which it reads and changes text. It needs a
name, a category, a description, an example and a procedure.

```scheme
(define-command 'shout 'editing "Add an exclamation mark." "(shout cx)"
  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) "!")))
(bind-key "C-c !" 'shout)
```

A command typed by `M-x` that needs arguments uses `define-interactive`. One that asks as
it goes uses `prompt!`, which ends by running another command.

## Modes and hooks

```scheme
(define-minor-mode 'focus-mode "Focus" "Keep to the task.")
(bind-key-in 'focus-mode "C-c f" 'undo)
(add-hook! 'focus-mode-hook 'announce
  (lambda (cx) (message! cx "Focus")))
(file-mode! "*.conf" 'text-mode)
```

Vyne runs hooks by itself; `vyne api add-hook!` says which there are. No hook yet follows
typing or the cursor.

## Packages

A package is a Scheme file. Load it with `require`, whose path is looked for beside the
file that requires it:

```scheme
;; (require "packages/focus.scm")
```

What other files may use from it is named with `provide`; commands and keys it defines
work without. Requiring it again, as `C-c C-b` in the init file does, reads it anew. This
is for `require`: `load` needs a full path.

It may call everything listed here. Begin the names of what it defines with the package's
name, since all names share one place. `define-documented` is understood only in the init
file and in code evaluated while Vyne runs, not in files loaded from them. There is no
package manager yet.

## What there is to build interfaces with

Prompts with candidates and previews (`prompt!`), menus (`define-menu`), buffers of text
shown by display rules in splits, panels and popups (`display-rule!`), faces on text that
matches a pattern (`font-lock!`) and messages (`message!`). Layouts, components and state
of a package's own are planned and not built.

## Rules to follow

- Names beginning with `%` are Vyne's own workings and may change. The rest is
  [version 1 of the interface](stability.md); `(vyne-api-version)` returns the version.
- A command must not wait or loop for long. Long work belongs in a task: `start-task!`.
- Evaluating code runs it with the user's access to files and processes. Show the user what
  you add to their configuration.
