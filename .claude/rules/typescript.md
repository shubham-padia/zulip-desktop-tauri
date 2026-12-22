---
paths:
  - "**/*.ts"
---

# TypeScript

- Keep `strict`, `noUncheckedIndexedAccess` and
  `exactOptionalPropertyTypes` on.
- No `any` and no type assertions. Data from outside is parsed in Rust,
  which sends precise types.
- Name variables, functions and files in `snake_case`, and types in
  `PascalCase`, as zulip/zulip does.
- Use `import type` for types.
- Model states as a discriminated union, not a set of booleans. Make
  each `switch` exhaustive.
- Await every promise, or handle its rejection where it is started.
- Prefer modern JavaScript to a utility library.
- Turn off a lint rule only for one line, with the reason beside it.
