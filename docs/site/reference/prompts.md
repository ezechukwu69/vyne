<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: prompts

## `accept-any-input!`

```scheme
(accept-any-input! cx)
```

Let any text answer the prompt the same command asks, and have RET give what is typed where the candidates for it have not come yet. Without this, a prompt whose candidates a procedure computes takes only one of them, and RET waits for them.

Example:

```scheme
(begin (prompt! cx "Line: " "take-line" (lambda (typed) (list typed)))
       (accept-any-input! cx))
```

## `accept-candidate!`

```scheme
(accept-candidate! cx)
```

Answer the prompt the command was run in as minibuffer-accept does, after the command's edits, its other requests and any select-candidate!: with the selected candidate, going into it if it is a directory of a file prompt. The candidates are those matching the input as the command leaves it, and an edit of the input selects the first, or none in a file prompt whose input ends in /. With none selected, a file prompt and a prompt for text take the input, and others take it only if it is a candidate, saying No match otherwise. If a directory listing arrives while the command runs, the answer is what RET would give then, though the command saw no candidates. Only run-command! comes later; a prompt! the same command asks for is refused, as this prompt is still open when it is asked. Of this and accept-input!, the last asked counts. Running outside a prompt is an error.

Example:

```scheme
(if (prompt-candidates cx) (accept-candidate! cx) #f)
```

## `accept-input!`

```scheme
(accept-input! cx)
```

Answer the prompt the command was run in with its input as it is, whatever is selected, as minibuffer-accept-input does, after the command's edits and its other requests. A prompt that requires one of its candidates says No match unless the input is one. Of this and accept-candidate!, the last asked counts. Running outside a prompt is an error.

Example:

```scheme
(if (prompt-candidates cx) (accept-input! cx) #f)
```

## `close-prompt!`

```scheme
(close-prompt! cx)
```

Close the prompt the command was run in without answering it, after the command's edits and its other requests, such as showing a buffer. Of this, accept-candidate! and accept-input!, the last asked counts. Running outside a prompt is an error.

Example:

```scheme
(if (prompt-candidates cx) (close-prompt! cx) #f)
```

## `command-data`

```scheme
(command-data cx)
```

Return the strings the command was run with: those a prompt-with-data! kept, for a command receiving its answer; the path in the way, for a command that write-file! runs; or what a task came to, for the command start-task! names. Otherwise the list is empty.

Example:

```scheme
(command-data cx)
```

## `count-prompt-matches!`

```scheme
(count-prompt-matches! cx forward)
```

Have the prompt the same command asks count what its input, read as a regular expression with capitals counting, matches in the buffer the command was run in. In place of the count of candidates it shows which match a search from the cursor would go to, onward if forward is true and back if not, and how many there are. With no prompt asked, the command says there is no prompt.

Example:

```scheme
(begin (prompt-text! cx "Pattern: " "take-pattern" "")
       (count-prompt-matches! cx #t))
```

## `define-matching-style`

```scheme
(define-matching-style name procedure)
```

Define a way of matching a prompt's input, or replace the one of its name. The procedure takes what was typed and the list of the candidates' texts, and returns those that match, the best first, each one it was given and once. It runs beside typing, and is given 2 seconds. The matching-style setting and set-matching-style! take its name.

Example:

```scheme
(define-matching-style 'ending
  (lambda (typed candidates)
    (filter (lambda (candidate) (ends-with? candidate typed)) candidates)))
```

## `history-order`

```scheme
(history-order cx)
```

Return whether the prompt the command was run in lists what was chosen before first. Return #f too if the command was not run in a prompt.

Example:

```scheme
(history-order cx)
```

## `matching-style`

```scheme
(matching-style cx)
```

Return how the input of the prompt the command was run in is matched: words, prefix, substring, regexp or flex. Return #f if the command was not run in a prompt.

Example:

```scheme
(matching-style cx)
```

## `preview-themes!`

```scheme
(preview-themes! cx)
```

While a prompt is open, draw with the theme its selected candidate names, and with the settings' themes again once it closes. It is for the prompt the same command asks, or else the one the command runs in. With neither, the command says there is no prompt.

Example:

```scheme
(begin (prompt! cx "Look: " "pick-look" (theme-names))
       (preview-themes! cx))
```

## `prompt!`

```scheme
(prompt! cx label command candidates)
```

Ask the user to choose among candidates. Each is a string, or a list of a string and then, each only if wanted, a note shown beside it, what kind of thing it is, which clients may mark it with (command, file, directory or buffer), the keys that do what choosing it does, a preview, text in lines that a client may show beside the list while the candidate is selected, and, if the preview is text of the buffer, the position where it begins there, written in digits, so that it is shown in the colours of its syntax, a heading, and a word to narrow by. Those with the same heading are listed together under it, the headings in the order first given; give an empty string for a position there is none of. Typing a letter and a space leaves those whose word to narrow by, or else heading, begins with that letter, and matches what follows among them. In place of the list there may be a source: a procedure that is given the input and returns such a list. It runs beside commands, as a task does, and again once the input has changed; all that it returns is offered, in its order. When one is chosen the command named is run, and prompt-answer gives it the choice.

Example:

```scheme
(prompt! cx "Colour: " "pick-colour"
  (list "red" (list "blue" "calm") (list "undo" "Undo." "command" "C-/")))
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

## `prompt-candidates`

```scheme
(prompt-candidates cx)
```

Return the candidates that matched the input of the prompt the command was run in, best first, each as the string that accepting it would answer with: in a file prompt it begins with the directory, and a directory ends with /. The list is empty if nothing matches, if the prompt is for text, and while a directory is being listed. Return #f if the command was not run in a prompt. Like all a command reads, this is what there was when it began.

Example:

```scheme
(let ([offered (prompt-candidates cx)])
  (if offered (message! cx (number->string (length offered))) #f))
```

## `prompt-command`

```scheme
(prompt-command cx)
```

Return the name of the command that gets the answer of the prompt the command was run in, or #f if it was not run in a prompt.

Example:

```scheme
(prompt-command cx)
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

## `prompt-for-file?`

```scheme
(prompt-for-file? cx)
```

Return whether the command was run in a prompt that asks for a file.

Example:

```scheme
(prompt-for-file? cx)
```

## `prompt-history`

```scheme
(prompt-history name)
```

Return the texts kept under a name, the latest first, as a list of strings. The answers to a command's prompts are kept under the command's name; a script may keep a list of its own under any other. They outlast the server only if the setting save-history is on.

Example:

```scheme
(prompt-history "my-package-urls")
```

## `prompt-history-add!`

```scheme
(prompt-history-add! cx name text)
```

Keep a text first in the list kept under a name, in the place of the same text if it was there, and have it kept between runs as the answers to prompts are. An empty text is not kept.

Example:

```scheme
(prompt-history-add! cx "my-package-urls" "https://example.com")
```

## `prompt-secret!`

```scheme
(prompt-secret! cx label command)
```

Ask the user for a secret such as a password or a passphrase. The input is shown as dots, and neither it nor the answer is kept in the history of answers or listed with the command's others. The command named is then run, and prompt-answer gives it the text, which it must use and drop at once: never put it in a buffer, a message, a log, a file or a command's arguments.

Example:

```scheme
(prompt-secret! cx "Passphrase: " "unlock")
```

## `prompt-selected`

```scheme
(prompt-selected cx)
```

Return the index, in the list prompt-candidates gives, of the candidate selected when the command began, or #f if none was or the command was not run in a prompt.

Example:

```scheme
(let ([at (prompt-selected cx)])
  (if at (message! cx (list-ref (prompt-candidates cx) at)) #f))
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

## `select-candidate!`

```scheme
(select-candidate! cx index)
```

Select a candidate of the prompt the command was run in, by its index in the list prompt-candidates gives, after the command's edits and its other requests. The candidate chosen is selected even if it has moved, as the edits may have it do; if it is no longer among those matching, the command says so and a following accept-candidate! does nothing. If a command asks twice, the last one counts. An index that is not in the list is an error, as is running outside a prompt.

Example:

```scheme
(if (prompt-selected cx) (select-candidate! cx 0) #f)
```

## `set-history-order!`

```scheme
(set-history-order! cx on)
```

List the candidates chosen before in answer to the same command first, the latest first, or do not. A candidate that is what was typed stays ahead of them. It is for the prompt the same command asks, or else the one the command runs in, in place of the history-order setting. With neither, the command says there is no prompt.

Example:

```scheme
(begin (prompt! cx "Colour: " "pick-colour" (list "red"))
       (set-history-order! cx #t))
```

## `set-matching-style!`

```scheme
(set-matching-style! cx name)
```

Match the input of a prompt in the way named: words (every word, in any order), prefix, substring, regexp, flex (the characters in order, with any between) or a style of define-matching-style. It is for the prompt the same command asks, or else the one the command runs in, in place of the matching-style setting. With neither, the command says there is no prompt.

Example:

```scheme
(begin (prompt! cx "Colour: " "pick-colour" (list "red"))
       (set-matching-style! cx "flex"))
```
