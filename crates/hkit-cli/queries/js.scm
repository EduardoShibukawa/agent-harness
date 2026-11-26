; JS definitions. Arrow functions are captured only at program/export level to
; avoid nested callbacks (`.map(x => ...)`), plus class fields and methods.
(function_declaration name: (identifier) @nm) @sp
(program
  (lexical_declaration
    (variable_declarator name: (identifier) @nm value: (arrow_function))) @sp)
(export_statement
  (lexical_declaration
    (variable_declarator name: (identifier) @nm value: (arrow_function))) @sp)
(class_declaration name: (identifier) @nm) @sp
(method_definition name: (property_identifier) @nm) @sp
(class_body
  (field_definition property: (property_identifier) @nm value: (arrow_function)) @sp)
(import_statement source: (string) @imp)
(string) @use
(template_string) @use
(comment) @comment
