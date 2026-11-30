<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: tabs

## `close-tab!`

```scheme
(close-tab! cx)
```

After the command ends, take the tab the window shows off its tab line and show the one to its right, or else to its left. The buffer stays open. The only tab stays, and there is a message.

Example:

```scheme
(close-tab! cx)
```

## `keep-tab!`

```scheme
(keep-tab! cx)
```

After the command ends, make the tab the window shows one that stays, if it is a preview.

Example:

```scheme
(keep-tab! cx)
```

## `move-tab!`

```scheme
(move-tab! cx by)
```

After the command ends, move the tab the window shows this many places to the right, or to the left if negative, as far as the ends.

Example:

```scheme
(move-tab! cx -1)
```

## `move-tab-to-other-window!`

```scheme
(move-tab-to-other-window! cx)
```

After the command ends, move the tab the window shows to the next window, which shows it and gets the keyboard. Panels and popups are not among those. The only tab stays, and there is a message, as there is if there is no other window.

Example:

```scheme
(move-tab-to-other-window! cx)
```

## `preview-tab!`

```scheme
(preview-tab! cx)
```

Give a preview tab to the file this command opens with open-file!: one that the next preview in the window takes the place of, unless it has been typed in, kept or opened some other way first. The buffer stays open. A file that has a tab there already keeps it.

Example:

```scheme
(preview-tab! cx)
```

## `select-tab!`

```scheme
(select-tab! cx by)
```

After the command ends, show the buffer of the tab this many to the right of the one the window shows, or to the left if negative, going round at the ends of its tab line.

Example:

```scheme
(select-tab! cx 1)
```
