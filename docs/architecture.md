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
area free and reports its position (`place_page`), and `pages/layout.rs` puts the page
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
exception: a slow disk must not hold up a switch, so another thread saves it
afterwards.

## The Edit menu on Windows

Tauri's own items for "Copy" and similar commands press the key of the command,
and are always shortcuts for the same key. If no web view takes the key, the
menu takes it and presses it again, without end. So the app has items of its own
that aren't shortcuts, and show the key only in their text. They press it with
`enigo`, because Windows has only an unsafe function for that.

## Shortcuts on Windows

WebView2 gives a key only to the page that has the keyboard, so the menu never
sees its own shortcuts. `crates/webview-keys/` asks WebView2 about each key first,
and `take_key` in `menu.rs` decides whether it belongs to the menu. A shortcut in
the menu has to be in `command_for_key` too.

This also works on pages of other sites, such as during a login, because no page
takes part in it. Ctrl+Shift+C is the exception: the web app formats code with it,
so its page gets the key first. `bridge/shortcuts.ts` gives it back if the page has
no use for it, and the app accepts that once for each time that the user pressed it.

That package is the only one that may contain `unsafe` code, because nothing safe
gives this event to an app. Each block says why it is right.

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
- `settings.copy.json`: the last settings that the app saved. If the first file is
  damaged, the app uses all of these.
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

## People who come from zulip-desktop

This app is installed next to zulip-desktop, and both can be open.

- The first start copies the organizations, the settings and the position of the
  window. Later starts don't, whatever people do in zulip-desktop.
- People log in again, because WebKit and WebView2 can't use the session of
  Electron. Drafts and the size of the text stay behind too.
- The app doesn't copy the choice to start at login. zulip-desktop may still do
  that, and two apps would open.
- If the app can't read an old file, it tells the user once. It still tries to
  read a damaged list of organizations at each start.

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
