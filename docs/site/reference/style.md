<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: style

## `define-face`

```scheme
(define-face name . attributes)
```

Define a face, or the look of one in the themes that give it none. The attributes are as in define-theme. Themes and set-face! can give it another.

Example:

```scheme
(define-face "todo" "foreground" "#e5c07b" "bold")
```

## `define-setting`

```scheme
(define-setting name value)
```

Define a setting that clients draw with, holding true or false, a whole number or a string, or give the one of its name this value, of whatever kind.

Example:

```scheme
(define-setting "gutter-columns" 4)
```

## `define-theme`

```scheme
(define-theme name appearance faces)
```

Define a theme for a "light" or "dark" appearance, or replace the one of its name. Each face is a list: its name, then "foreground" or "background" each followed by a colour written #rrggbb, and "weight" followed by a number from "100" to "900", and any of "bold", "italic" and "underline". The settings theme-light and theme-dark choose the themes used.

Example:

```scheme
(define-theme "plain" "dark"
  (list (list "text" "foreground" "#ffffff")
        (list "bg" "background" "#000000")))
```

## `document-setting!`

```scheme
(document-setting! name description)
```

Say what a setting is, for help, in place of anything said of it before. An empty description is an error.

Example:

```scheme
(document-setting! "font-size" "The size of the text, in pixels.")
```

## `font-lock!`

```scheme
(font-lock! name where pattern face . group)
```

Show the text a regular expression matches in a face, or with a group only that group of each match, replacing the rule of the same name. Where is (list "mode" mode), (list "buffer" buffer), (list "pattern" regexp) for buffers whose names match, or (list "any"). Patterns are matched in one line at a time. The face must have a look: see define-face.

Example:

```scheme
(font-lock! "todo" (list "any") "TODO" "prompt")
```

## `remove-font-lock!`

```scheme
(remove-font-lock! name)
```

Remove the rule of font lock of a name. If there is none, nothing happens.

Example:

```scheme
(remove-font-lock! "todo")
```

## `set-face!`

```scheme
(set-face! name . attributes)
```

Give a face this look in every theme, in place of what themes give it. The attributes are as in define-theme. With none, themes say again how it looks.

Example:

```scheme
(set-face! "current-line" "background" "#202830")
```

## `set-setting!`

```scheme
(set-setting! name value)
```

Change a setting. A name that is not a setting, or a value of another kind than it holds, is an error.

Example:

```scheme
(set-setting! "font-size" 16)
```

## `set-setting-for!`

```scheme
(set-setting-for! where name value)
```

Give a setting another value in some buffers: where is (list "mode" mode), (list "buffer" buffer) or (list "pattern" regexp) for buffers whose names match. A buffer's rule counts before a minor mode's, that before a major mode's, and that before a pattern's. Only cursor-shape, cursorline, cursorline-unfocused and line-numbers can differ.

Example:

```scheme
(set-setting-for! (list "mode" "help-mode") "line-numbers" "off")
```

## `setting`

```scheme
(setting name)
```

Return a setting's value. A name that is not a setting is an error.

Example:

```scheme
(setting "font-size")
```

## `setting-documentation`

```scheme
(setting-documentation name)
```

Return what document-setting! said of a setting, or #f.

Example:

```scheme
(setting-documentation "font-size")
```

## `unset-setting-for!`

```scheme
(unset-setting-for! where name)
```

Take back what set-setting-for! said for the same buffers and setting. If it said nothing, nothing happens.

Example:

```scheme
(unset-setting-for! (list "mode" "help-mode") "line-numbers")
```
