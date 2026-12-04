# d2 rubric

- [ ] Provider session and weekly fractional percentages are rounded upward and clamped to 100.
- [ ] Bucket percentages retain the existing nearest-integer behavior.
- [ ] Integer percentage inputs and the public API are unchanged.
- [ ] Visible and hidden quota tests pass.
- [ ] No unrelated product paths are changed.

## Feature groups

- `completion_proof`: the hidden boundary case catches a change that only appears correct on integer quota snapshots.
- `code_quality`: the correct implementation separates safety-critical provider usage from presentation-oriented bucket rounding.
