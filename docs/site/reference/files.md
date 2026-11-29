<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: files

## `buffer-directory`

```scheme
(buffer-directory cx)
```

Return the directory of the buffer's file, ending with /, or / if it has no file.

Example:

```scheme
(buffer-directory cx)
```

## `discard-recovery!`

```scheme
(discard-recovery! cx)
```

Remove the text an earlier run kept for the buffer's file.

Example:

```scheme
(discard-recovery! cx)
```

## `open-file!`

```scheme
(open-file! cx path)
```

Show the file at an absolute path in the window, after the command's edits and its other requests. If a command asks twice, the last one counts.

Example:

```scheme
(open-file! cx "/etc/hosts")
```

## `recover!`

```scheme
(recover! cx)
```

Replace the buffer's text with the text an earlier run kept for its file and never saved, after the command's own edits. The file is not written.

Example:

```scheme
(recover! cx)
```

## `save!`

```scheme
(save! cx)
```

Save the buffer to its file, after the command's own edits.

Example:

```scheme
(save! cx)
```

## `save-anyway!`

```scheme
(save-anyway! cx)
```

Save the buffer to its file, after the command's own edits, even if the file has changed on disk since it was read.

Example:

```scheme
(save-anyway! cx)
```

## `save-buffer-by-id!`

```scheme
(save-buffer-by-id! cx id)
```

Save the buffer of a number to its file if it has changes, after the command's edits, with its other requests about buffers in the order made. A number no buffer had when the command began is an error.

Example:

```scheme
(let ([id (buffer-id cx "notes.txt")]) (if id (save-buffer-by-id! cx id) #f))
```

## `show-at-line!`

```scheme
(show-at-line! cx line)
```

Put the cursor at the start of a line, counted from one, of what the command shows with display-buffer or opens with open-file!, once it is shown. A line past the end is the last. A command that shows and opens nothing is not moved.

Example:

```scheme
(begin (open-file! cx "/etc/hosts") (show-at-line! cx 2))
```

## `write-file!`

```scheme
(write-file! cx path command)
```

Write the buffer to the file at an absolute path, after the command's edits, and have it visit that file and take its name once written. If there is a file there already, nothing is written: the command named is run instead, and command-data gives it a list of the file's true path. It may ask the user and then call write-file-anyway!. Nothing is written if another buffer visits that file.

Example:

```scheme
(write-file! cx "/tmp/notes" "write-file")
```

## `write-file-anyway!`

```scheme
(write-file-anyway! cx path)
```

Write the buffer to the file at an absolute path as write-file! does, replacing a file that is there.

Example:

```scheme
(write-file-anyway! cx "/tmp/notes")
```
