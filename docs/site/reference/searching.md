<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: searching

## `search-regexp`

```scheme
(search-regexp cx id pattern from)
```

As search-text, for the first stretch that a regular expression matches. A pattern that cannot be read is an error.

Example:

```scheme
(search-regexp cx (buffer-id cx (buffer-name cx)) "[0-9]+" 0)
```

## `search-regexp-backward`

```scheme
(search-regexp-backward cx id pattern before)
```

As search-regexp, for the last stretch that begins before a position.

Example:

```scheme
(search-regexp-backward cx (buffer-id cx (buffer-name cx)) "[0-9]+" (buffer-size cx))
```

## `search-text`

```scheme
(search-text cx id text from)
```

Return where a text first is, at or after a position, in the buffer of a number as it was when the command began, as a list of its start and end, or #f if it is not found. Capitals count. For the buffer shown, give (buffer-id cx (buffer-name cx)).

Example:

```scheme
(search-text cx (buffer-id cx (buffer-name cx)) "TODO" 0)
```
