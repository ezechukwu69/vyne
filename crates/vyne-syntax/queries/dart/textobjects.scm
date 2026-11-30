; Written for Vyne.
(function_declaration
  body: (_) @function.inside) @function.around

(method_declaration
  body: (_) @function.inside) @function.around

(class_declaration
  body: (_) @class.inside) @class.around

(comment)+ @comment.around
