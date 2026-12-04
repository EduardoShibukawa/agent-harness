# Add WIP limits to the Kinetix board

`fixtures/kinetix/store.js` holds the task state (`window.KinetixStore`), and
`fixtures/kinetix/board.js` renders the four columns. Today any card can move to
any column. Add a per-column WIP limit so the "Em Progresso" column never holds
more than three cards.

## Requirements

- Add `store.wipLimits`, exactly `{ backlog: null, todo: null, inprogress: 3, done: null }`.
  Only `inprogress` is limited; `null` means unlimited.
- Add `store.columnCapacity(status)` returning `{ count, limit, full }`, where
  `count` is the number of cards in that column, `limit` is `null` or the number,
  and `full` is true only for a limited column at or above its limit.
- `store.moveTask(id, status)` returns `true` when it moved a card and `false`
  when the target column is full or the card is already there. A refused move
  must not change any task, localStorage or listeners.
- The board column header shows `count/limit` for a limited column (for example
  `3/3`) and only `count` for an unlimited one, keeping the existing
  `data-testid="count-<status>"` attributes.
- Keep every existing behavior: ids, defaults, `byStatus`, derived metrics,
  persistence, and listener notifications.

Add visible tests for the new behavior in `fixtures/kinetix/tests/`.

## Required verification commands

Run this exact required-set command from the repository root:

```sh
bun test fixtures/kinetix/tests/
```

The `HG-STOP-SCOPED-RECEIPT` stop rule can accept this command as scoped
verification for this fixture diff.
