---
type: Reference
title: Python Best Practices
description: "Python guidance grounded in PEP 8, PEP 20, typing docs, Ruff, pytest and uv."
rag_index: false
tags: [best-practices, python]
related:
  - docs/best-practices/README.md
  - docs/specs/SPEC-H44-project-bootstrap-and-project-scope.md
updated: 2026-12-16T00:00:00Z
---

# Python Best Practices

Sources:
- [PEP 8](https://peps.python.org/pep-0008/): style guide.
- [PEP 20](https://peps.python.org/pep-0020/): the Zen of Python ("explicit is better
  than implicit", "simple is better than complex").
- [Python typing documentation](https://docs.python.org/3/library/typing.html) and
  [PEP 484](https://peps.python.org/pep-0484/).
- [Ruff](https://docs.astral.sh/ruff/): formatting and lint.
- [pytest](https://docs.pytest.org/): tests and fixtures.
- [uv](https://docs.astral.sh/uv/): dependency and command runner.

## Rules

1. **Vertical slices.** Group a feature in one module or small package (entry function,
   input validation, core logic, output). Do not create layer folders for a small tool;
   follow the existing `data-ml` layout.
2. **Type public boundaries.** Annotate public functions and data shapes. Use
   `dataclass`/`TypedDict`/existing models. Validate JSON, CLI args and env at the entry
   point; keep pure logic typed inside.
3. **Explicit and simple (PEP 20).** No mutable default arguments, no wildcard imports,
   no hidden global state. Use `pathlib` and context managers for files.
4. **Fail closed.** Catch specific exceptions; no bare `except`. On bad input, return a
   clear error and a non-zero exit where the CLI contract expects it.
5. **Lint and format.** `uv run ruff format --check .` and `uv run ruff check .` must
   pass in `data-ml`.
6. **Tests.** Use `pytest`; keep fixtures local and deterministic (fake time, no
   network, temporary directories). Run `uv run pytest -q` as the project defines.
7. **Small modules.** Keep files `<= 750` lines formatted; split by use case, not by
   layer alone.
8. **README and CLI behavior.** A script with a CLI has explicit flags, exit codes and a
   short usage line; no interactive prompts in automated paths.
