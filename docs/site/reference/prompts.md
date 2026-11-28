<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: prompts

## `%prompt!`

```scheme
(%prompt! cx label command candidates)
```

Ask the user to choose among candidates, each a list of a text and perhaps a note. See prompt!.

Example:

```scheme
(%prompt! cx "Colour: " "pick-colour" (list (list "red")))
```

## `prompt!`

```scheme
(prompt! cx label command candidates)
```

Ask the user to choose among candidates, each a string, or a list of a string and a note shown beside it. When one is chosen the command named is run, and prompt-answer gives it the choice.

Example:

```scheme
(prompt! cx "Colour: " "pick-colour" (list "red" (list "blue" "calm")))
```

## `prompt-answer`

```scheme
(prompt-answer cx)
```

Return what the user answered if the command was run to receive the answer to a prompt, and #f otherwise.

Example:

```scheme
(prompt-answer cx)
```

## `prompt-file!`

```scheme
(prompt-file! cx label command initial)
```

Ask the user for a file, beginning with an input such as a directory ending with /, and completing the names in the directory it has reached. The command named is then run, and prompt-answer gives it the path, which need not exist.

Example:

```scheme
(prompt-file! cx "Find file: " "find-file" (buffer-directory cx))
```
