; Written for Vyne, after the grammar's tags.scm.
(class_declaration
  name: (identifier) @name) @item

(mixin_declaration
  (identifier) @name) @item

(extension_declaration
  name: (identifier) @name) @item

(extension_type_declaration
  name: (extension_type_name
    (identifier) @name)) @item

(enum_declaration
  name: (identifier) @name) @item

(function_declaration
  signature: (function_signature
    name: (identifier) @name)) @item

(getter_declaration
  signature: (getter_signature
    name: (identifier) @name)) @item

(setter_declaration
  signature: (setter_signature
    name: (identifier) @name)) @item

(method_signature
  [
    (function_signature
      name: (identifier) @name)
    (getter_signature
      name: (identifier) @name)
    (setter_signature
      name: (identifier) @name)
  ]) @item
