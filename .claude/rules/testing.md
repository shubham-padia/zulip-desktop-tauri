---
paths:
  - "**/*.test.ts"
  - "**/*.rs"
---

# Tests

- Test through interfaces that are meant to stay stable: what the user
  does, `window.electron_bridge`, IPC messages, the settings file. Avoid
  tests of small internal functions that break on every refactor.
- Assert the resulting state, not only that a call succeeded.
- Cover failures: bad input, no network, a server that errors or is
  slow, a corrupt settings file.
- Share setup between the success and failure cases, so that a failure
  test can't pass for the wrong reason.
- Check that each new test fails when the change is reverted.
- A TypeScript test fails if the code logs an error, uses the internet, or
  never uses a replacement for `console`. A test that expects an error replaces
  `console.error()`. See `tools/strict-tests.ts`.
- The TypeScript tests run every line of `ui/` and `bridge/`, and `tools/check`
  fails if they miss one. `vitest.config.ts` lists the few exceptions.
- Tests never touch the internet. Run a fake Zulip server on localhost.
- Tests never use the developer's profile, keychain or running app.
- Never wait for a fixed time. Wait for a condition, or use a fake clock.
  A flaky test is a priority bug: fix it, don't retry or skip it.
- Name IDs, times and other values so that the reader can see which ones
  matter to the test.
