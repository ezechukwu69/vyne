; Written for Vyne: a definition, and what follows the name it defines.
(list
  .
  (symbol) @_define
  .
  (_)
  .
  (_)+ @function.inside
  (#match? @_define "^%?define")) @function.around

(list
  .
  (symbol) @_define
  (#match? @_define "^%?define")) @function.around

(comment)+ @comment.around
