---
type: Reference
title: TypeScript Best Practices
description: "TypeScript guidance grounded in the TypeScript strict handbook, Google TypeScript Style Guide, ESLint/Prettier and Vitest."
rag_index: false
tags: [best-practices, typescript]
related:
  - docs/best-practices/README.md
  - packs/typescript.json
updated: 2026-12-16T00:00:00Z
---

# TypeScript Best Practices

Sources:
- [TypeScript: strict mode](https://www.typescriptlang.org/tsconfig/strict.html) and the
  [TypeScript Handbook](https://www.typescriptlang.org/docs/handbook/intro.html).
- [Google TypeScript Style Guide](https://google.github.io/styleguide/tsguide.html).
- [ESLint](https://eslint.org/docs/latest/) and [Prettier](https://prettier.io/docs/).
- [Vitest](https://vitest.dev/guide/): test runner used in the adapters.
- [Vertical Slice Architecture (Jimmy Bogard)](https://www.jimmybogard.com/vertical-slice-architecture/).

## Rules

1. **Vertical slices.** For app code, keep a feature's UI, state/API call, types and
   tests together in one feature folder instead of spreading them across global
   `components/`, `hooks/` and `services/` folders. For small libraries, one file per
   clear purpose is enough.
2. **Strict types.** Enable `strict: true`. Do not use `any`: use `unknown` at inputs and
   narrow it. Give exported functions explicit parameter and return types. Prefer literal
   unions to loose `string` when the set is fixed.
3. **No silent async failures.** Await or return every promise; handle rejections at the
   boundary. Do not leave floating promises or empty `catch` blocks.
4. **Pure logic at the core, effects at the edges.** Keep transformations and validation
   in pure functions; isolate I/O, timers and environment access so they can be tested
   with fakes.
5. **Lint and format.** Follow the project's ESLint and Prettier config; `tsc --noEmit`
   (or the project build) must pass with no errors.
6. **Tests.** Use the existing runner (Vitest in adapters). Co-locate tests with the
   slice; fake timers/network; assert behavior, not implementation details.
7. **Small modules.** Keep files `<= 750` lines formatted; split by feature.
8. **DOM and accessibility.** For UI, use semantic elements and labels; do not remove
   focus outlines; test keyboard paths when behavior changes.
