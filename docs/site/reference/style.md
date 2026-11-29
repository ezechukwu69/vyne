<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: style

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

Define a theme for a "light" or "dark" appearance, or replace the one of its name. Each face is a list: its name, then "foreground" or "background" each followed by a colour written #rrggbb, and any of "bold", "italic" and "underline". The settings theme-light and theme-dark choose the themes used.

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

## `set-setting!`

```scheme
(set-setting! name value)
```

Change a setting. A name that is not a setting, or a value of another kind than it holds, is an error.

Example:

```scheme
(set-setting! "font-size" 16)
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
