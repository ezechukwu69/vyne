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

## `%prompt-keep!`

```scheme
(%prompt-keep! cx data)
```

Hand these strings back with the answer to the prompt the same command asks for. See prompt-with-data!.

Example:

```scheme
(%prompt-keep! cx (list "notes.txt"))
```

## `command-data`

```scheme
(command-data cx)
```

Return the strings the command was run with: those a prompt-with-data! kept, for a command receiving its answer, or the path in the way, for a command that write-file! runs. Otherwise the list is empty.

Example:

```scheme
(command-data cx)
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

## `prompt-text!`

```scheme
(prompt-text! cx label command initial)
```

Ask the user for any text, beginning with an input that may be empty. The command named is then run, and prompt-answer gives it what was entered.

Example:

```scheme
(prompt-text! cx "Name: " "greet" "")
```

## `prompt-with-data!`

```scheme
(prompt-with-data! cx label command candidates data)
```

As prompt!, and keep a list of strings, which command-data gives the command that is run with the answer. It carries what the question was about, which another user's question cannot overwrite.

Example:

```scheme
(prompt-with-data! cx "Sure? " "confirmed" (list "no" "yes") (list "notes.txt"))
```
