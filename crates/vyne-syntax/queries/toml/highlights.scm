; Written for tree-sitter-toml-ng 0.7.0, after the query that comes with it, with keys
; captured alone so that a pair's value keeps its own face.

(comment) @comment

(string) @string

(escape_sequence) @string.escape

(quoted_key) @property

(bare_key) @property

(table
  [
    (bare_key)
    (quoted_key)
    (dotted_key)
  ] @type)

(table_array_element
  [
    (bare_key)
    (quoted_key)
    (dotted_key)
  ] @type)

(table [ (dotted_key (bare_key) @type) (dotted_key (dotted_key (bare_key) @type)) ])

(table_array_element [ (dotted_key (bare_key) @type) (dotted_key (dotted_key (bare_key) @type)) ])

(boolean) @boolean

[
  (integer)
  (float)
] @number

[
  (offset_date_time)
  (local_date_time)
  (local_date)
  (local_time)
] @string.special

[
  "."
  ","
] @punctuation.delimiter

"=" @operator

[
  "["
  "]"
  "[["
  "]]"
  "{"
  "}"
] @punctuation.bracket
