<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: help

## `called-name`

```scheme
(called-name cx)
```

Return the name of the function whose call is being typed at the cursor, if documentation-source! or its documentation gives a line for it in the buffer's major mode, and #f otherwise.

Example:

```scheme
(message! cx (or (called-name cx) "No call here"))
```

## `command-documentation`

```scheme
(command-documentation cx name)
```

Return what there is to say of a command, whether users are offered it or not, as a list of its description, category, example, "yes" or "no" for being offered, and the keys that ran it when the command began, joined by commas. Return #f if there is no command of the name.

Example:

```scheme
(command-documentation cx "undo")
```

## `command-names`

```scheme
(command-names cx)
```

Return the names of every command, those offered to users first.

Example:

```scheme
(length (command-names cx))
```

## `definition-place`

```scheme
(definition-place name)
```

Return where the definition of a command or function can be gone to, as a list of "file" and the path of a file of yours, or "vyne" and the name of a file of Vyne's, and then the line, as text. Return #f where no file is known, as for code evaluated while Vyne runs. For a command the core runs itself, it is the Rust that runs.

Example:

```scheme
(definition-place "display-buffer")
```

## `definition-source`

```scheme
(definition-source name)
```

Return where the command or function of a name is defined and the source of the definition, as a list of two strings, or #f if there is none to show: Vyne's own Scheme, what the init file and evaluated code define at their top level, and the Rust of the helpers.

Example:

```scheme
(car (definition-source "display-buffer"))
```

## `documentation-source!`

```scheme
(documentation-source! mode entries)
```

Say what to show at the cursor in buffers of a major mode while a call of one of some names is typed. Each entry is a list of a name and the line to show for it, which may be empty to show nothing. An entry replaces the one of its name. In scheme-mode every documented function has one already.

Example:

```scheme
(documentation-source! 'toml-mode (list (list "version" "version: the release, as text")))
```

## `function-documentation`

```scheme
(function-documentation name)
```

Return what documents the function of a name, as a list of its category, the names of its arguments, its description and an example, or #f if it has none.

Example:

```scheme
(function-documentation "car")
```

## `function-names`

```scheme
(function-names)
```

Return the names of the functions that have documentation: Vyne's own and those described with %document!, in order.

Example:

```scheme
(length (function-names))
```

## `key-bindings`

```scheme
(key-bindings cx)
```

Return the key sequences in effect in the buffer when the command began, each as a list of the keys and the command they run. The keys of prompts and searches are not among them.

Example:

```scheme
(length (key-bindings cx))
```

## `keymap-bindings`

```scheme
(keymap-bindings cx name)
```

Return the key sequences that the keymap of a name binds, such as that of a mode, each as a list of the keys and the command they run. A name with no keymap has none. The global keymap has no name: key-bindings returns what is in effect.

Example:

```scheme
(keymap-bindings cx "help-mode")
```

## `markdown-line`

```scheme
(markdown-line cx markdown)
```

Return the one line of Markdown that says what it is about, formatted: the first declaration it quotes as code, or else the first line that says something. Return #f if there is none.

Example:

```scheme
(markdown-line cx "## A **bold** title")
```

## `setting-names`

```scheme
(setting-names)
```

Return the names of the settings, in order.

Example:

```scheme
(car (setting-names))
```

## `show-documentation!`

```scheme
(show-documentation! cx text)
```

Show a text in the \*help\* buffer, which is displayed as display-buffer says, and keep it among the pages that help-back goes back through.

Example:

```scheme
(show-documentation! cx "shout adds an exclamation mark.")
```

## `show-markdown-at-cursor!`

```scheme
(show-markdown-at-cursor! cx markdown)
```

After the command ends, show Markdown formatted in a box beside the cursor, in up to half the window's lines, until the next key or until the cursor or the text changes. C-g only puts it away. Where there is more than fits, the last line ends in an ellipsis.

Example:

```scheme
(show-markdown-at-cursor! cx "Press **RET** to go on.")
```

## `vyne-source`

```scheme
(vyne-source file)
```

Return the text of a file that Vyne is built from and carries with it, as definition-place names it, or #f for another name.

Example:

```scheme
(vyne-source "help.scm")
```
