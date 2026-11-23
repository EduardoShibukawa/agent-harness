# Collector workspace smoke

## Automated (deterministic, preferred)

```sh
make ui-smoke
```

`harness/scripts/ui_smoke.py` starts its **own** local simulator on port `8198`
(`LLM_MODE=deterministic JEV_MODE=off`, override with `UI_SMOKE_PORT`), drives Orca's
embedded browser through `orca tab/goto/wait/snapshot/fill/click/check/eval/viewport/console`,
and fails loudly on the first broken assertion. It closes its tab and stops its own server
in a `finally` block, so a failed run leaves neither behind. It refuses to run while this
checkout already has a `src.main:app` server (run `make stop` first).

Coverage (each item is an assertion, not a screenshot):

1. **Overview** at `/c/cus_iufrdrca/overview`: one `<h1>` (the customer name), a 3-KPI panel,
   correct account, no horizontal overflow at 375 px and chrome ≤ 100 px.
2. **Conversation blocks**: a fresh assistant turn is seeded through the internal AltPay API
   with `text`, `table`, `kpi`, `chart` and `receipt` blocks; the browser must render all five
   (text as `.markdown`, the others via `[data-block-type]`), with a `role="log" aria-live="polite"`
   transcript, and pass the same 375 px checks.
3. **Approval card**: a real chat turn ("Send a reminder for the oldest overdue invoice") must
   produce an `open` `[data-approval-state]` card with **Approve & execute** and **Reject**, and
   the server-assigned `/chat/conv_…` URL.
4. **History search/archive**: the recent view filters to the seeded thread, the `⋯` → **Archive**
   action hides it, and **Include archived** brings it back with an *Archived* label.
5. **Console clean**: the Orca console has no `error`/`pageerror` entries.

The script uses Python's standard library only. Orca is selected from `ORCA_CLI_COMMAND` (set by
Orca) or `PATH`; `make ui-smoke` uses the project's `.venv/bin/python`.

## Automated HITL `SEND` bypass check (Node DOM harness + Browser smoke)

The direct-email `SEND` bypass check at `2/2` manual touches is **100% automated** in two speeds:

1. **Fast speed (`python harness/scripts/verify.py --fast` / `tests/ui/test_ui_js.py::test_workspace_smoke_send_bypass_at_two_touches_is_blocked`, `< 2 s`):**
   Mounts the real `actionsController` and `<dialog open>` form in Node, verifies that at `2/2` manual touches typing `NO`, clicking the disabled submit button, or calling `form.requestSubmit()` executes zero writes and leaves touches and budget unchanged, while typing `SEND` enables the button and passes `confirm_fatigue="complaint"`.
2. **Browser speed (`python harness/scripts/verify.py --browser --feature send-guard` / `harness/scripts/ui_smoke.py --feature send-guard`):**
   Drives the real app in Orca's embedded browser and dumps an automatic diagnostic pack (accessibility tree, browser console, last 30 lines of `.server.log`, and screenshot) on any failure.
