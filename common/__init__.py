"""Neutral leaves shared by the AltPay vendor (`altpay/`) and the collections product (`src/`).

Nothing here imports `altpay`, `src` or `etl`: both sides depend on `common`, never on each other's
internals (ARCH-32). `tests/contract/test_import_boundaries.py` enforces it."""
