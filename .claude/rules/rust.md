---
paths:
  - "**/*.rs"
---

# Rust

- `tools/check rust` passes at every commit.
- No `unwrap()` or `expect()` outside tests, unless an `#[expect]` gives the
  reason why it can't fail. No panic in response to input.
- Use one error type per module, and add context as an error travels up.
  Errors that reach the UI carry a code to translate, not English text.
- Wrap each string that a menu, dialog or notification shows in `tr` or
  `tr_with` (`src-tauri/src/i18n.rs`). Pass a literal, or the tool that
  collects the strings doesn't find it. A number can have a plural, as in the
  tooltip in `src-tauri/src/tray.rs`. `tools/check rust` doesn't notice that
  `en.json` is out of date.
- Never hold a `std::sync::Mutex` guard across an `.await`, and don't
  block the main thread or the async runtime.
- Use newtypes for IDs and origins (`OrganizationId`), and enums for
  states, so that wrong combinations don't compile.
- Deserialize outside data into precise structs, and test the malformed
  cases.
- The workspace forbids `unsafe`, except in `crates/webview-keys/`. Find a safe
  crate, or ask.
- Put platform code behind one interface per feature, not `#[cfg]` in the
  middle of the logic. Prefer `cfg!`, which the compiler checks on every
  platform.
