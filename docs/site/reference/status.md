<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: status

## `define-status-segment!`

```scheme
(define-status-segment! name side priority . procedure)
```

Declare a segment of every window's status line, in the place of any of its name, or after those there are. The side is 'left or 'right. The priority is a number from 1 to 255: where there is too little room, the segment of the highest is shortened or left out first. A procedure is given a command's context and returns the text to show for that buffer, or #f to show nothing. It is run beside typing, as the hook status-hook, when your window turns to another buffer, once you pause and when a task of yours ends, so what it said last stays until then. Without a procedure the segment reads what set-segment! gives it; "buffer", "position", "modes", "progress" and "encoding" are written by Vyne while nothing else is.

Example:

```scheme
(define-status-segment! "lines" 'right 5
  (lambda (cx) (string-append (number->string (line-count cx)) " lines")))
```

## `define-tab-label!`

```scheme
(define-tab-label! procedure)
```

Say what tabs read. The procedure is given a command's context and returns the label of that buffer's tab, or #f for the usual one: the buffer's name, with directories where two files share a name. It is run as a status line segment's procedure is, so a tab reads the usual label until its buffer has been looked at, and the segment name "tab-label" is taken. A procedure that returns #f for every buffer gives the usual labels back.

Example:

```scheme
(define-tab-label!
  (lambda (cx) (and (buffer-path cx) (string-append "· " (buffer-name cx)))))
```

## `remove-status-segment!`

```scheme
(remove-status-segment! name)
```

Take the segment of a name off every status line. If there is none, nothing happens.

Example:

```scheme
(remove-status-segment! "project")
```

## `set-segment!`

```scheme
(set-segment! cx name text)
```

Make the segment of the status line of a name read this text for the command's buffer, once the command ends; an empty string takes it off the line. It stays until set again. The segment must have been declared: see define-status-segment!.

Example:

```scheme
(set-segment! cx "words" "3 words")
```
