<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: browser

## `browse!`

```scheme
(browse! cx address)
```

After the command ends, show a web address (http or https) in the surface \*browser\*, in the window on macOS; any other client shows the address as a line. An address of another kind is an error.

Example:

```scheme
(browse! cx "https://example.com")
```

## `link-at`

```scheme
(link-at cx)
```

Return the web address (http or https) under the cursor, else the first on its line, or #f if there is none.

Example:

```scheme
(link-at cx)
```

## `open-external!`

```scheme
(open-external! cx address)
```

Open a web address (http or https) in the browser of the system, which open (macOS), xdg-open (Linux) or start (Windows, through a shell that has sh) finds. An address of another kind is an error.

Example:

```scheme
(open-external! cx "https://example.com")
```

## `open-link!`

```scheme
(open-link! cx address)
```

Ask whether to open a web address (http or https) in Vyne's browser or in the browser of the system, and open it there. An address of another kind is an error.

Example:

```scheme
(open-link! cx "https://example.com")
```
