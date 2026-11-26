; TS/TSX definitions. TS uses `type_identifier` for class names and
; `public_field_definition` for arrow class fields (unlike JS).
(function_declaration name: (identifier) @nm) @sp
(program
  (lexical_declaration
    (variable_declarator name: (identifier) @nm value: (arrow_function))) @sp)
(export_statement
  (lexical_declaration
    (variable_declarator name: (identifier) @nm value: (arrow_function))) @sp)
(class_declaration name: (_) @nm) @sp
(method_definition name: (property_identifier) @nm) @sp
(class_body
  (public_field_definition name: (property_identifier) @nm value: (arrow_function)) @sp)
(import_statement source: (string) @imp)
(string) @use
(template_string) @use
(comment) @comment
