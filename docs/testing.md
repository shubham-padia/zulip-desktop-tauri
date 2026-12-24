# Testing

Zulip's [testing philosophy](https://zulip.readthedocs.io/en/latest/testing/philosophy.html)
also applies here. [The rules for tests](../.claude/rules/testing.md) say how
to write one.

## Kinds of tests

- `cargo test -p zulip-desktop-core` has most tests. They need no window, so keep
  decisions in the core.
- `pnpm test run` tests the shell and the bridge in Node.js, with jsdom as the
  page.
- The files in `src-tauri/tests/` start the real app, with servers of their own.
  Use them for what only the system, its web view and the app show together.

`tools/check` runs all that need no window.

## Tests that start the app

Each one is a file, and the comment at its start says more. These keep the window
hidden:

```bash
cargo test --test isolation -- --ignored
```

| File                | Systems      | Checks that                                          |
| ------------------- | ------------ | ---------------------------------------------------- |
| `isolation`         | all          | accounts don't share logins, and stay logged in      |
| `custom_css`        | all          | the user's CSS changes the pages                     |
| `electron_bridge`   | all          | the web app and the app talk to each other           |
| `log_file`          | all          | the app starts when it can't write its logs          |
| `hostile_page`      | all          | a page can't disturb the rest of the app             |
| `moved_server`      | all          | pages follow a server to its new address             |
| `outage`            | all          | pages open when their server or login site is back   |
| `proxy`             | all          | pages and the app use the proxy                      |
| `zoom`              | all          | each organization has its own zoom                   |
| `private_folders`   | Linux, macOS | other users can't read the app's files               |
| `arriving_page`     | Linux        | another site can't use the bridge while a page loads |
| `notification_text` | Linux        | the desktop gets the right notifications             |
| `silent_desktop`    | Linux        | the app works if the desktop never answers           |
| `window_size`       | Linux        | the window doesn't grow at each start                |
| `end_of_session`    | Windows      | drafts stay when the user logs out                   |

These show the window, and most of them take the focus, the mouse or the clipboard.
Don't run them while somebody uses the computer. Most need the shell:

```bash
pnpm build:ui
cargo test --features tauri/custom-protocol --test background_page -- --ignored
```

| File                 | Systems        | Checks that                                                      |
| -------------------- | -------------- | ---------------------------------------------------------------- |
| `downloads`          | all            | only the open page saves files                                   |
| `downloaded_file`    | Linux          | a click on its notification selects a downloaded file            |
| `background_page`    | Linux, Windows | a hidden page leaves the keyboard alone                          |
| `closing`            | Linux          | the app goes on without its window                               |
| `code_shortcut`      | Linux          | a text gets Ctrl+Shift+C before the menu                         |
| `copied_picture`     | Linux          | other programs get a picture that the user copies                |
| `first_frame`        | Linux          | the window starts in the theme that the user chose               |
| `go_back`            | Linux          | going back from an invitation opens the login page               |
| `hidden_print`       | Linux          | only the open page can print                                     |
| `hung_page`          | Linux          | a page can load again if it hangs; add `--test-threads=1`        |
| `larger_text`        | Linux          | the list has its room if the text of the system is larger        |
| `links`              | Linux          | links open in the browser                                        |
| `list_menu`          | Linux          | the list keeps the keyboard after its menu                       |
| `login`              | Linux          | a login comes back from the browser                              |
| `notification_click` | Linux          | a click on a notification shows the window                       |
| `open_menu`          | Linux          | a menu opens in the right place, and the app quits meanwhile     |
| `page_background`    | Linux          | a page has the right color behind it in each theme               |
| `print`              | Linux          | the web app can print while it waits for messages                |
| `reopen`             | Linux          | the app starts again if it is opened while it quits              |
| `shortcuts`          | Linux          | the shortcuts of the menu work in a page                         |
| `shown_page`         | Linux          | only the page of the open organization is on screen              |
| `tray`               | Linux          | the tray icon and the dock count messages                        |
| `video_place`        | Linux          | a video doesn't change the next window                           |
| `first_window`       | Windows        | the first window fits on the screen                              |
| `keyboard`           | Windows        | a page gets what the user types                                  |
| `switching`          | Windows        | the page has the keyboard after a switch                         |
| `macos`              | macOS          | the full screen, the menus and http work; add `--test-threads=1` |

On Linux, some of them need xdotool, a window manager or Wayland.
[ci.yml](../.github/workflows/ci.yml) shows how to start each one.

On a server or in a container, give these tests a screen that nobody sees, and a
session bus. On Ubuntu, that needs the packages `dbus` and `xvfb`:

```bash
xvfb-run --auto-servernum --server-args="-screen 0 1280x1024x24 -noreset" \
  dbus-run-session cargo test --test isolation -- --ignored
```

## Run only a part

```bash
# Tests whose names contain a text, such as the name of a file
cargo test -p zulip-desktop-core links
cargo test -p zulip-desktop-core a_missing_file_is_not_an_error

# One file, or the tests in it whose names match
pnpm test run ui/shell.test.ts
pnpm test run ui/shell.test.ts -t "F6"
```

Before you add a test that waits for something or opens the app, run it many
times. One that fails once in a hundred times fails almost every day on GitHub.

```bash
for run in {1..100}; do pnpm test run ui/shell.test.ts -t "F6" || break; done
```

## When a test fails for no clear reason

These are for the tests in TypeScript:

- **The code logged an error.** Any error that a test doesn't expect makes it
  fail, because a user would have had that problem too. Correct the code first.
  Only if the error belongs to the test, replace `console.error()` there.
- **Nothing called a replacement for `console`.** The error that the test expects
  never happened.
- **The code asked a server on the internet.** Replace the command that does it.
- **A line has no test.** `pnpm test run --coverage` names the lines.

## Check that a test works

Take out the code that the test is about, and see it fail. This finds a test that
would pass without the app doing anything.

[cargo-mutants](https://mutants.rs) does this for a whole file of the core. It
makes many small mistakes, one at a time, and lists those that no test notices.
Some of them change nothing that a test could see.

```bash
cargo mutants -p zulip-desktop-core -f crates/core/src/links.rs -- --lib
```
