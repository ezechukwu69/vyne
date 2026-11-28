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
