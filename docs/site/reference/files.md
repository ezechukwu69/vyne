<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: files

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
