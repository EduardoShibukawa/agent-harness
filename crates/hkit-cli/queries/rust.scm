; Rust definitions and module imports. `@sp` is the definition range, `@nm` its name.
(function_item name: (identifier) @nm) @sp
(struct_item name: (type_identifier) @nm) @sp
(enum_item name: (type_identifier) @nm) @sp
(trait_item name: (type_identifier) @nm) @sp
(mod_item name: (identifier) @nm) @sp
(use_declaration) @imp
(mod_item name: (identifier) @imp)
(line_comment) @comment
(block_comment) @comment
