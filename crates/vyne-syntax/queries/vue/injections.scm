; Vyne's own, after those of tree-sitter-grammars/tree-sitter-vue (MIT) and the HTML
; ones they inherit, with Rust's regular expressions for Neovim's Lua patterns.

; <script> and <script setup>: JavaScript.
((script_element
  (start_tag) @_tag
  (raw_text) @injection.content)
  (#not-match? @_tag "\\slang\\s*=")
  (#set! injection.language "javascript"))

; <script lang="ts"> and the like: the language named.
(script_element
  (start_tag
    (attribute
      (attribute_name) @_lang
      (quoted_attribute_value
        (attribute_value) @injection.language)))
  (raw_text) @injection.content
  (#eq? @_lang "lang"))

; <style>: CSS.
((style_element
  (start_tag) @_tag
  (raw_text) @injection.content)
  (#not-match? @_tag "\\slang\\s*=")
  (#set! injection.language "css"))

; <style lang="scss"> and the like: the language named, if Vyne has its grammar.
(style_element
  (start_tag
    (attribute
      (attribute_name) @_lang
      (quoted_attribute_value
        (attribute_value) @injection.language)))
  (raw_text) @injection.content
  (#eq? @_lang "lang"))

; {{ msg }} and v-if="ok" and the like: TypeScript, which JavaScript is part of.
((interpolation
  (raw_text) @injection.content)
  (#set! injection.language "typescript"))

(directive_attribute
  (quoted_attribute_value
    (attribute_value) @injection.content)
  (#set! injection.language "typescript"))

; <a style="...">: CSS.
((attribute
  (attribute_name) @_attr
  (quoted_attribute_value
    (attribute_value) @injection.content))
  (#eq? @_attr "style")
  (#set! injection.language "css"))
