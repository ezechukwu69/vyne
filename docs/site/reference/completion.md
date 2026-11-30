<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: completion

## `define-completion-source!`

```scheme
(define-completion-source! name procedure)
```

Offer more completions, or replace the source of this name. The procedure takes the word being typed and returns the candidates for it, each a string, or a list of a string and a note shown beside it. It is asked once for each word, runs beside typing as a task does, and those it returns that begin with what has been typed are offered.

Example:

```scheme
(define-completion-source! 'greetings
  (lambda (word) (list "hello" (list "howdy" "informal"))))
```

## `define-snippet-source!`

```scheme
(define-snippet-source! name procedure)
```

Offer snippets as completions, or replace the source of this name. The procedure takes the word being typed and the major mode of its buffer, such as "rust-mode", and returns the snippets for them, each a list of the word that offers it, its body, and perhaps a note shown beside it. A body is written as language servers write snippets: ${1:name} is a place to fill in, which TAB goes between in the order of their numbers, and $0 is where to end up. It is asked once for each word, as define-completion-source! asks.

Example:

```scheme
(define-snippet-source! 'loops
  (lambda (word mode)
    (if (equal? mode "rust-mode")
        (list (list "for" "for ${1:item} in ${2:items} {\n\t$0\n}"))
        (list))))
```
