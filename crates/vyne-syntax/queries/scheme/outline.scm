; Written for Vyne: what a definition names, whether (define name ...),
; (define (name ...) ...) or a form such as (define-command "name" ...).
(list
  .
  (symbol) @context
  .
  [
    (symbol) @name
    (string) @name
    (list . (symbol) @name)
  ]
  (#match? @context "^%?define")) @item
