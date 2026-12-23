# Architecture

The app is a window with a web app from each Zulip server in it, and a small
page of its own around them. This page explains how the parts work together.
Comments in the code explain the details, and [AGENTS.md](../AGENTS.md) has the
rules to follow.

## Parts

| Part              | Code           | Runs in                         | Job                                               |
| ----------------- | -------------- | ------------------------------- | ------------------------------------------------- |
| Core              | `crates/core/` | The app's process               | Decides everything that doesn't need Tauri        |
| App               | `src-tauri/`   | The app's process               | Connects the core to web views and the system     |
| Shell             | `ui/`          | A web view of its own           | Draws everything around the organization pages    |
| Organization page | From a server  | A web view for each             | The Zulip web app                                 |
| Bridge            | `bridge/`      | Inside of the organization page | Gives the web app `window.electron_bridge` to use |

The web view of an organization lies on top of the shell. The shell leaves an
area free and reports its position (`place_page`), and `pages.rs` puts the page
of the active organization there. If a page doesn't load, its web view is
hidden, and the shell explains the problem in the same place.

## State

`State` in the core has the organizations, the settings, and what is known about
each page, such as its unread count. `app_state::change` is the only way to
change it. It then updates everything that shows the state: the shell, the
pages, the menu, the tray icon and the badge.

The shell gets a whole `Snapshot` each time and draws it. It never changes its
copy. It calls a command instead, and gets the new state back. So the shell can
load again at any time, and can't disagree with the menu or the tray icon.

A change by the user is saved before it applies. If that fails, the state stays
as it was, and the shell offers to try again. The active organization is an
exception: the user can switch to it even if that can't be saved.

## The Edit menu on Windows

Tauri's own items for "Copy" and similar commands press the key of the command,
and are always shortcuts for the same key. If no web view takes the key, the
menu takes it and presses it again, without end. So the app has items of its own
that aren't shortcuts, and show the key only in their text. They press it with
`enigo`, because Windows has only an unsafe function for that.

## Messages

- **The shell** calls the commands in `commands.rs`. `ui/commands.ts` has a
  function for each.
- **An organization page** can only call the commands in `bridge.rs`. Each page
  gets a capability of its own when it opens, for the address of that
  organization. During a login with another service, the same web view shows that
  service, which must not reach the app.

The types come from Rust. `cargo test` writes them to `generated/`.

The web app expects some answers at once, for example whether the user is idle.
The app sends these to the bridge beforehand, as a `PageMessage`.

## What we trust

- **A server is not trusted.** It chooses the organization's name, its icon, its
  links and the text of notifications. It must not learn about other
  organizations, or start a program.
- **Links** go through `links.rs`, which decides whether they open in the app or
  in the browser. The app ignores a link if the user can't have clicked it.
- **Each organization has its own profile**, with its cookies and storage. The
  app deletes it when the user disconnects the organization.
- **The page says who is logged in**, so that the app can tell two accounts on
  one server apart. The app saves the name and the email address with the
  organization. It never logs them, and no server learns about another account.

## Files

The app's folder in the system's folder for settings has:

- `organizations.json`, `settings.json` and `window.json`. `JsonFile` replaces a
  file in one step, and keeps a copy of one that is damaged.
- `organizations.copy.json`: the same list again. If the first file is damaged,
  the app takes from here what it can't read there.
- `organization-icons/`: copies of the organizations' icons, for when a server is
  down.
- `updates.json`: what happened to the last update.
- `restarted`: that the app ended only to start again, so that it shows its
  window. The app deletes it when it starts.
- `reset.json`: that the user asked to delete everything. The app does that when
  it starts again.
- `zoom.json`: the size of the text in each organization. A damaged one is
  replaced.
- `import.json`: what the app has taken over from zulip-desktop. It only reads
  the files of zulip-desktop, so that people can go back. On Linux, its snap and
  its Flatpak have folders of their own, and the app takes the one that was used
  last and has organizations.

The logs and the profiles are where each system keeps such data. Administrators
have their own file. See [managed installations](managed-installations.md).
Other users of the computer can't open the app's folders.

## Isolation of pages on Linux

WebKitGTK 4.1 only keeps the processes of pages away from the user's files if the
app asks for that. So the app starts itself again with a variable that turns this
on. First it tries whether the system permits it, because no page would open
otherwise. Some systems, such as Ubuntu 24.04, can refuse it, and then the app
goes on without it. So does the AppImage, whose folder the pages could not read.

Pages can still use the fonts in the user's font folders. But a font there that
is a link to another folder in the home folder is missing.

This can't find everything that WebKitGTK needs for a page. If a page can't start
with the sandbox, WebKitGTK ends the app. The app then says so, and never tries
without the sandbox by itself. The user can set
`WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1` for that. The log always says when the
pages are not isolated.

## Tests

- `cargo test -p zulip-desktop-core` has most tests. They need no window, so keep
  decisions in the core.
- `pnpm test run` tests the shell and the bridge in Node.js, with jsdom as the
  page.
- `cargo test --test isolation -- --ignored` opens the app hidden, with servers
  of its own, and checks that accounts don't share logins. On Windows,
  `end_of_session` does the same for drafts when the user logs out. There,
  `keyboard` checks that a page gets what the user types. It shows the window.
- `cargo test --test log_file -- --ignored` also opens the app hidden, and checks
  that it starts when it can't write its logs. `hostile_page` does the same for
  what a page may not do to the rest of the app. On Linux, `silent_desktop` does
  it for notifications that the desktop never answers, and `notification_text`
  for texts that D-Bus doesn't take.
- `cargo test --features tauri/custom-protocol --test shown_page -- --ignored`
  checks on Linux that a second start shows only the page of the open
  organization. It needs `pnpm build:ui` first, and shows the window. CI runs it
  under Wayland, and also `notification_click`, which checks that a click on a
  notification brings the window to the front.
