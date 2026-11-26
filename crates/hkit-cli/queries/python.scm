; Python definitions (decorated ones start at the decorator line), imports, and routes.
(function_definition name: (identifier) @nm) @sp
(class_definition name: (identifier) @nm) @sp
(decorated_definition definition: (function_definition name: (identifier) @nm)) @sp
(decorated_definition definition: (class_definition name: (identifier) @nm)) @sp
(import_statement) @imp
(import_from_statement) @imp
(decorator
  (call
    function: (attribute object: (identifier) @router attribute: (identifier) @mth)
    arguments: (argument_list (string) @rt))) @deco
(call
  function: (identifier) @router2
  arguments: (argument_list
    (keyword_argument name: (identifier) @kw value: (string) @pfxstr)))
(string) @use
(comment) @comment
