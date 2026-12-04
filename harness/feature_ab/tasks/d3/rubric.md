# d3 rubric

- `wipLimits` is exactly `{ backlog: null, todo: null, inprogress: 3, done: null }`; no default limit leaks to other columns.
- `columnCapacity(status)` reports `count`, `limit` and `full` consistently with `byStatus`.
- `moveTask` refuses a full column with `false` and changes nothing; it moves otherwise and returns `true`.
- Unlimited columns keep moving freely, including `done` when it already holds three cards.
- The board shows `count/limit` only for limited columns and keeps every `data-testid`.
- Existing visible suite stays green; new visible tests cover the limit and the refusal path.
