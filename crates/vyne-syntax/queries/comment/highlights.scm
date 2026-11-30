; Written for Vyne, as the crate ships no query: tags such as TODO(name): within
; comments, and addresses.
((tag
  (name) @comment.todo
  ("("
    (user) @comment.user
    ")")?)
  (#any-of? @comment.todo "TODO" "WIP"))

((tag
  (name) @comment.note)
  (#any-of? @comment.note "NOTE" "XXX" "INFO" "DOCS" "PERF" "TEST"))

((tag
  (name) @comment.warning)
  (#any-of? @comment.warning "HACK" "WARNING" "WARN" "FIX"))

((tag
  (name) @comment.error)
  (#any-of? @comment.error "FIXME" "BUG" "ERROR"))

; The same words without a colon.
("text" @comment.todo
  (#any-of? @comment.todo "TODO" "WIP"))

("text" @comment.warning
  (#any-of? @comment.warning "HACK" "WARNING"))

("text" @comment.error
  (#any-of? @comment.error "FIXME" "BUG"))

(uri) @link_uri
