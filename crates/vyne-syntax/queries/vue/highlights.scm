; Vyne's own, after those of tree-sitter-grammars/tree-sitter-vue (MIT), which inherit
; from HTML's: the script, the styles and the expressions get their faces from the
; languages injected into them.

(tag_name) @tag

(erroneous_end_tag_name) @tag

(doctype) @keyword

(comment) @comment

(attribute_name) @attribute

(attribute
  (quoted_attribute_value) @string)

(entity) @string.escape

; v-if, v-for and the rest; : and @ and # are short for v-bind, v-on and v-slot.
(directive_name) @keyword

[
  ":"
  "@"
  "#"
  "."
] @keyword

(directive_value) @attribute

(dynamic_directive_inner_value) @variable.parameter

(directive_modifier) @function.method

[
  "{{"
  "}}"
] @punctuation.special

[
  "["
  "]"
] @punctuation.bracket

[
  "<"
  ">"
  "</"
  "/>"
] @punctuation.bracket

"=" @operator
