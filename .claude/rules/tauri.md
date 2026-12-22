---
paths:
  - "src-tauri/**"
  - "bridge/**"
  - "ui/commands.ts"
---

# Tauri

## Security

- An organization's web app is remote content. Give its web view its own
  capability, limited by its label and by `remote.urls`, with only the
  commands that `electron_bridge` needs.
- By default, **every command registered with `invoke_handler` is allowed
  for every window and web view**. List each command in `build.rs`, so that
  it needs a permission.
- List the enabled capabilities in `tauri.conf.json`. Otherwise every
  file in the `capabilities` folder is active.
- On Linux, Tauri can't tell a request from an `<iframe>` apart from one
  from the page that holds it. Don't rely on capabilities alone: each
  command that an organization's page can call also checks the calling
  web view and its current URL.
- A command that an organization's page can call works out the
  organization from the calling web view, never from an argument.
- Use the narrowest plugin permissions and scopes. Never give an
  organization page `fs`, `shell` or `http`.
- Set a strict `app.security.csp` for the app's own pages. Leave
  `dangerousDisableAssetCspModification` off.
- Decide on every navigation (`on_navigation`) and new window. Compare
  parsed origins, never string prefixes.
- Open only `https:`, `http:` and `mailto:` URLs directly. Pass any other
  scheme to the browser through a page (`link_page`), so that the browser
  asks before it starts another program.

See Tauri's docs on [capabilities](https://v2.tauri.app/security/capabilities/)
and [permissions](https://v2.tauri.app/security/permissions/).

## Structure

- Rust owns state, settings, networking and the operating system. The
  shell draws the `Snapshot` that Rust sends it.
- Change the state through `app_state::change`, so that every part of the
  app sees the change.
- Keep commands thin: parse, call a function in `crates/core/`, and
  return. Test that function directly.
- Derive `TS` on a type that TypeScript also needs, instead of writing it
  twice.

## Platforms

- Each platform has a different web engine: WebView2 on Windows,
  WKWebView on macOS, WebKitGTK on Linux. Something that works on one is
  untested on the others. Zulip's web app must run on all three.
- When Tauri lacks something Electron has, write down the options and
  ask. Don't drop the feature silently.
