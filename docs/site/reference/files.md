<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: files

## `discard-recovery!`

```scheme
(discard-recovery! cx)
```

Remove the text an earlier run kept for the buffer's file.

Example:

```scheme
(discard-recovery! cx)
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
