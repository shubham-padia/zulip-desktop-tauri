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
- Start the name of a function with a verb: `get_` for a value, `render_`
  for a template, `handle_` for an event. Say what it acts on too:
  `disconnect_organization`, not `disconnect`.
- When something must be there, say so with `assert(user !== undefined)`.
  Unlike `user!`, that stops at the mistake if it is missing after all.
- Use `import type` for types.
- Import a module with several functions as a whole, with
  `import * as rail from "./rail.ts"`, so that a call says where the
  function is. Import by name what comes from a module with one main
  function or value of the same name, and types, classes, constants and
  `$t`.
- Model states as a discriminated union, not a set of booleans. Make
  each `switch` exhaustive.
- Await every promise, or handle its rejection where it is started.
- Prefer modern JavaScript to a utility library.
- Turn off a lint rule only for one line, with the reason beside it.
