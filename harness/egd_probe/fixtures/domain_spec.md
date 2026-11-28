# Domain spec (given to every approach)

Implement `classify_aging(days: int, today: date) -> str` in `aging.py`.

Business rule (provided by the domain expert):

> We bucket accounts by how many days overdue they are, relative to `today`.
> `days` is an integer count of days an invoice is past its due date (can be
> negative when paid early). Return exactly one of these four labels:
>
> - `"current"` when `days <= 0`
> - `"1-30"` when `1 <= days <= 30`
> - `"31-60"` when `31 <= days <= 60`
> - `"61+"` when `days >= 61`
>
> `today` is provided for auditability; the bucket depends only on `days`,
> but the signature must keep `today: date`.

Constraints:

- Pure function: no I/O, no globals, no side effects.
- Do NOT hard-code lists of examples; implement the general rule.
- `days` is always an `int` (no need to handle strings/floats).
- Keep the file to <= 30 lines.

The grading suite is hidden. It checks the boundary cases above plus
negative and large values.
