# Fix Python complexity analysis (`analyze_indented`)

The anti-slop ratchet scores source files with `analyze_source_complexity`.
`analyze_indented` in `crates/hkit-core/src/complexity.rs` mishandles Python
docstrings, comment-only lines, and trailing whitespace. Fix it to follow these rules.

## Interface (unchanged)
- `analyze_source_complexity(path: &str, source: &str) -> SourceComplexity`
  has fields `max_function_lines: u32` and `max_nesting_depth: u32`.
- Dispatch by extension is unchanged; non-`.py` paths and empty input are unchanged.

## Rules for `.py`
- A line is *inside a string* when it lies after the line that opens a multi-line
  `"""`/`'''` string, up to and including the line that closes it. Toggle on each
  `"""`/`'''` occurrence; a line that both opens and closes a string is not inside.
  Escapes and triple quotes inside `#` comments or one-line strings are out of scope.
- `def `/`async def ` lines inside a string are not functions.
- A body ends at the first line after the `def` that is not blank, not comment-only,
  not inside a string, and has indent <= the `def` indent (or at EOF).
- Length = lines from the line after `def` through the LAST body line that is code
  or inside a string. Blank and comment lines between body lines count; trailing
  blank/comment lines do not.
- Nesting = distinct indent steps (relative to the `def`) over body lines that are
  code (not blank, not comment-only, not inside a string). The line that opens a
  string counts as code.
- Nested defs still count as their own functions.

## Example
`"def f():\n    a = 1\n# note\n    b = 2\n"` -> `max_function_lines == 3`.

## Constraints
- Add visible unit tests in the existing `#[cfg(test)] mod tests` of `complexity.rs`;
  keep the existing tests green.
- Keep `complexity.rs` <= 750 lines; `cargo fmt` and `cargo clippy` clean.

Done when the repo's scoped verify passes: `cargo fmt --all -- --check`, `cargo clippy -p hkit-core --all-targets -- -D warnings`, `cargo test -p hkit-core`.
