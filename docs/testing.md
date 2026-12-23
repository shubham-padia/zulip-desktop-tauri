# Testing

Zulip's [testing philosophy](https://zulip.readthedocs.io/en/latest/testing/philosophy.html)
also applies here. [The rules for tests](../.claude/rules/testing.md) say how
to write one.

## Kinds of tests

- `cargo test -p zulip-desktop-core` has most tests. They need no window, so keep
  decisions in the core.
- `pnpm test run` tests the shell and the bridge in Node.js, with jsdom as the
  page.
- `cargo test --test isolation -- --ignored` opens the app hidden, with servers
  of its own, and checks that accounts don't share logins. On Windows,
  `end_of_session` does the same for drafts when the user logs out. There,
  `keyboard` checks that a page gets what the user types. It shows the window.
  So does `background_page`, on Linux and Windows. It crashes a hidden page while
  the user types somewhere else.
- `cargo test --test log_file -- --ignored` also opens the app hidden, and checks
  that it starts when it can't write its logs. `hostile_page` does the same for
  what a page may not do to the rest of the app. On Linux, `arriving_page` does
  it for another site that is still there while the organization's page loads,
  `silent_desktop` for notifications that the desktop never answers, and
  `notification_text` for what the desktop gets of the others. `custom_css`
  checks that the user's CSS changes the pages, `electron_bridge` that they and the
  app talk to each other, `outage` that they open when their server or the site to
  log in is back, and `moved_server` that they follow a server to a new address.
- `cargo test --features tauri/custom-protocol --test shown_page -- --ignored`
  checks on Linux that a second start shows only the page of the open
  organization, and that the user sees the error page of a login site. It needs
  `pnpm build:ui` first, and shows the window. CI runs it under Wayland, and also
  `notification_click`, which checks that a click on a notification brings the
  window to the front. `copied_picture`, `hidden_print`, `links`, `login` and
  `video_place` do this under X11, for a picture that the user copies, for the print
  dialog, for links that open in the browser, for a login that comes back from
  there and for a video in full screen. `downloads` runs on each system, and checks
  that only the open page saves files. `go_back` checks on Linux that going back
  from an invitation leads to the login page.

`tools/check` runs all that need no window. [AGENTS.md](../AGENTS.md) lists the
other commands.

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
