<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: syntax

## `grammar-names`

```scheme
(grammar-names)
```

Return the names of the grammars there are: those built in and those loaded since Vyne started.

Example:

```scheme
(grammar-names)
```

## `grammar-source!`

```scheme
(grammar-source! name from . revision-and-subdirectory)
```

Say where a grammar comes from: a directory by its whole path, or the address of a Git repository, then if wanted the tag or commit to build and the directory within the source that holds the grammar. One built before is loaded at once; one not yet built is fetched and compiled beside the editor when a session starts, and M-x install-grammar builds it at any time. Its code runs with all of your permissions: name only sources you trust, and a commit to keep what you run the same.

Example:

```scheme
(lambda ()
  (grammar-source! "zig" "https://github.com/tree-sitter-grammars/tree-sitter-zig" "v1.1.2"))
```

## `indent-folds`

```scheme
(indent-folds cx)
```

Return the parts of the buffer that may be folded away by their indentation, in order, each a list of a line followed by more indented ones and the last of those: what folding does in a buffer with no grammar. Lines count from zero.

Example:

```scheme
(indent-folds cx)
```

## `load-grammar!`

```scheme
(load-grammar! name library queries . symbol)
```

Load a grammar from a compiled Tree-sitter library, with a directory of its queries: highlights.scm, and outline.scm, textobjects.scm and indents.scm if there are those. Both are named by their whole paths. The library's function is tree\_sitter\_ and the name, unless another is given. It takes the place of any grammar of its name until Vyne stops. A grammar is native code, which runs with all of your permissions: load only one you trust.

Example:

```scheme
(lambda () (load-grammar! "zig" "~/grammars/zig.dylib" "~/grammars/zig/queries"))
```

## `syntax-capture-names`

```scheme
(syntax-capture-names cx)
```

Return the names syntax-captures takes in this buffer, or #f if it has no syntax.

Example:

```scheme
(syntax-capture-names cx)
```

## `syntax-captures`

```scheme
(syntax-captures cx name)
```

Return the stretches of a name in the buffer, in order, each its start and end, or #f if the buffer has no syntax. The name is a part such as function, class or comment, or any capture of the grammar's queries: see syntax-capture-names.

Example:

```scheme
(syntax-captures cx "function")
```

## `syntax-enclosing`

```scheme
(syntax-enclosing cx start end)
```

Return the start and end of the smallest part of the syntax that holds the stretch between two positions and more, or #f if there is none, or no syntax.

Example:

```scheme
(syntax-enclosing cx 0 0)
```

## `syntax-folds`

```scheme
(syntax-folds cx)
```

Return the parts of the buffer that may be folded away, in order, each a list of the line it starts on and the last line to fold under that one, or #f if the buffer has no syntax. Lines count from zero.

Example:

```scheme
(syntax-folds cx)
```

## `syntax-grammar`

```scheme
(syntax-grammar cx)
```

Return the name of the grammar that parsed the buffer's text, or #f if none has.

Example:

```scheme
(or (syntax-grammar cx) "no grammar")
```

## `syntax-indentation`

```scheme
(syntax-indentation cx first last unit)
```

Return the indentation the syntax gives the lines from first to last, counted from zero, with unit as one step: each a list of where a line's leading blanks start and end and what to put there. Lines it says nothing certain of are left out. Return #f if the buffer has no rules to indent by.

Example:

```scheme
(syntax-indentation cx 0 1 (buffer-setting cx 'indent-unit))
```

## `syntax-object`

```scheme
(syntax-object cx name inner start end)
```

Return the start and end of the part of a name to select when those positions are selected: the smallest that holds them and is not them, or else the next. With inner true it is what is within the part, such as a function's body. Return #f if there is none, or no syntax.

Example:

```scheme
(syntax-object cx "function" #f 0 0)
```

## `syntax-object-names`

```scheme
(syntax-object-names cx)
```

Return the names of the parts syntax-object takes in this buffer, such as function, or #f if it has no syntax.

Example:

```scheme
(syntax-object-names cx)
```

## `syntax-query!`

```scheme
(syntax-query! grammar kind query)
```

Add patterns to one of a grammar's queries until Vyne stops. The kind is highlights, symbols, objects or indents. A highlights pattern captures a part under any name, and the part is then drawn in the face syntax. and that name, if a theme or set-face! gives it one; later patterns count before earlier ones. A symbols pattern captures each as @item with @name and perhaps @context: see imenu. An objects pattern captures a part as @thing.around and what is within it as @thing.inside. An indents pattern captures as @indent a part whose later lines go one step further in, up to what it captures as @end.

Example:

```scheme
(syntax-query! "rust" 'highlights "(macro_invocation macro: (identifier) @macro.call)")
(set-face! 'syntax.macro.call 'foreground "#c678dd" 'bold)
```
