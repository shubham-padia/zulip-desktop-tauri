# Zulip desktop (Tauri)

Guidance for AI agents and people working on this repository. Claude
Code also loads `.claude/rules/` (by file path) and `.claude/skills/`
(on demand). With another agent, read the files there that match your
task.

## What this app is

A desktop shell for the Zulip web app, built on Tauri. Each organization's
Zulip server sends its own web app, which does all the messaging. This
app adds what a browser tab can't: several organizations in one window,
native notifications, a tray icon and unread badges, downloads,
auto-update and settings.

Don't rebuild a web app feature here. If the web app needs something new
from the desktop, extend `window.electron_bridge` in both repositories.

A sibling repository, `zulip-desktop-electron-experimental`, builds the
same app on Electron. The two share one design and one set of behaviors.
Say so when a change should be made in both.

## Standards

**Make the code easy to understand and hard to make dangerous mistakes
in.** This is Zulip's engineering philosophy, and it outranks speed.

- No detail is too small. If something is broken in any state, size,
  theme, language or platform, fix it before it merges.
- What isn't tested probably doesn't work.
- Understand before you code: what exists and why, what is really being
  asked, and how you will know that it works.
- Raise a design or product question instead of deciding it silently.
- Don't claim how something behaves without checking. Say how you know.

## Contracts with Zulip servers

Old and new servers both have to work, so treat these as public APIs.
The source of truth is the zulip/zulip repository.

- **`window.electron_bridge`**, typed in `web/src/electron_bridge.ts`. The
  web app checks for it to detect the desktop app, so the name stays
  even though this app is not Electron. Most methods are optional there
  because older apps lack them. Never change what an existing one means.
- **User agent**: starts with `ZulipElectron/<version>`. Servers use it to
  choose the desktop login flow and to reject old apps: below 5.4.3 is
  locked out, and below 5.9.3 gets a warning (`DESKTOP_MINIMUM_VERSION`
  and `DESKTOP_WARNING_VERSION` in `version.py`, as of December 2026).
  So this app sends the version of zulip-desktop that it is compatible
  with, and its own version after it. See `crates/core/src/user_agent.rs`.
- **Login flow**: single sign-on finishes in the system browser and
  returns an encrypted token through the clipboard
  (`decrypt_clipboard`, `web/src/portico/desktop-login.ts`).

## Where things are

- `crates/core/`: the app's logic, in Rust that doesn't know about Tauri.
  State, settings, storage, links and networking are here, with most of
  the tests.
- `src-tauri/`: the app itself. It connects the core to windows, web views
  and the operating system.
- `ui/`: the app's own page, called the **shell**, in TypeScript.
- `bridge/`: the script that gives an organization's page
  `window.electron_bridge`. It runs next to code from a server.
- `generated/`: TypeScript types that `cargo test` writes from the Rust
  ones. Commit them, and don't edit them.
- `translations/`: the text of the app in each language. Only translators
  change it, but `node tools/extract-strings.ts` updates `en.json`.
- `tools/`: scripts for development.

Put new logic in `crates/core/` unless it needs Tauri. To learn how the parts
work together, read `docs/architecture.md`.

## Architecture rules

- Web content from a server is untrusted. So is everything it sends:
  names, icons, URLs, notification text, bridge arguments.
- Parse untrusted data once, where it enters, into a precise type. Code
  after that point relies on the type.
- Give each organization a permanent ID. Never identify one by its
  position in a list, which changes when another one is removed. Name
  variables `organization_id`, never a bare `id`.
- Keep each piece of state in one place, and derive the rest.
- Organizations are isolated: one must never read another's session,
  storage or notifications.
- One organization failing to load must not affect the others.

See `.claude/rules/tauri.md` for the capability and security rules.

## Commands

```bash
pnpm install                             # set up
pnpm build:bridge                        # needed before cargo can build the app
tools/setup-git-repo                     # install the commit message hook
pnpm tauri dev -- -- --profile=test      # run the app with its own data
tools/check                              # every check; see the top of the file
cargo test -p zulip-desktop-core links   # the Rust tests that match a name
pnpm test run ui/shell.test.ts           # one file of TypeScript tests
cargo test --test isolation -- --ignored # logins stay apart; opens the app hidden
cargo test --test custom_css -- --ignored # the user's CSS changes the pages; opens the app hidden
cargo test --test electron_bridge -- --ignored # pages and the app talk to each other; opens the app hidden
cargo test --test log_file -- --ignored  # the app starts without logs; opens it hidden
cargo test --test hostile_page -- --ignored # a page keeps to its place; opens the app hidden
cargo test --test arriving_page -- --ignored # only on Linux: another site can't use the bridge; opens the app hidden
cargo test --test moved_server -- --ignored # pages follow a server to its new address; opens the app hidden
cargo test --test outage -- --ignored    # pages open after an outage; opens the app hidden
cargo test --test private_folders -- --ignored # not on Windows: other users can't read the files; opens the app hidden
cargo test --test reopen -- --ignored    # only on Linux: starts again after a quit; takes the focus
cargo test --features tauri/custom-protocol --test downloads -- --ignored # only the open page saves files; opens the app
cargo test --features tauri/custom-protocol --test background_page -- --ignored # not on macOS: a hidden page leaves the keyboard alone; needs xdotool on Linux; takes the focus
cargo test --features tauri/custom-protocol --test go_back -- --ignored # only on Linux: goes back from an invitation; needs xdotool; takes the focus
cargo test --features tauri/custom-protocol --test open_menu -- --ignored # only on Linux: ends with an open menu; needs xdotool; takes the mouse
cargo test --features tauri/custom-protocol --test copied_picture -- --ignored # only on Linux: other programs get a copied picture; needs xdotool; takes the focus and the clipboard
cargo test --features tauri/custom-protocol --test hidden_print -- --ignored # only on Linux: only the open page prints; takes the focus
cargo test --features tauri/custom-protocol --test links -- --ignored # only on Linux: links open in the browser; takes the focus
cargo test --features tauri/custom-protocol --test login -- --ignored # only on Linux: a login comes back from the browser; takes the focus and the clipboard
cargo test --features tauri/custom-protocol --test video_place -- --ignored # only on Linux: a video doesn't change the next window; needs xdotool; takes the focus
cargo test --test end_of_session -- --ignored # only on Windows: a shutdown keeps drafts
cargo test --features tauri/custom-protocol --test keyboard -- --ignored # only on Windows: typing works; takes the focus
cargo test --features tauri/custom-protocol --test macos -- --ignored --test-threads=1 # only on macOS: the full screen works; takes the focus
pnpm format; pnpm lint:eslint --fix; pnpm lint:css --fix; cargo fmt   # fix style
```

To run one test, or to find out why one fails, read
[docs/testing.md](docs/testing.md).

You need [uv](https://docs.astral.sh/uv/), Node.js 22.18 or later, pnpm, Rust,
and [what Tauri needs](https://v2.tauri.app/start/prerequisites/) on your system.

Always give a development copy a `--profile`. Without one it imports the
organizations of an installed zulip-desktop.

A coding agent must also pass `--hidden` or `--unfocused` every time, even
to start a second copy. Otherwise the window interrupts whoever is using
the computer.

## Workflow

Understand, propose, implement, verify.

1. Read the code you will change, its history (`git log -p -- <path>`),
   and the discussion behind it. The `read-czo` skill searches
   chat.zulip.org.
2. For anything not fully specified, explain your approach first.
3. Implement as a series of small commits.
4. Run `self-review`, then get an independent review.

For a bug, reproduce it first and find the cause. Add a test that fails
without the fix, then look for the same mistake elsewhere.

## Commits

Each commit is a **minimal coherent idea**:

- It passes lint, type checks and tests by itself, and includes its own
  tests, error handling and security checks.
- It never leaves the app worse, or shows the user something unfinished.
- Moving code, refactoring, and changing behavior are separate commits.
  Preparation comes before the feature.
- It never fixes, moves or removes something from earlier in the same
  series. Change the original commit instead (`git-rebase` skill).
- It has no debugging code, commented-out code or unrelated edits.
- It is usually under 100 changed lines, without generated files.

Messages look like `tray: Fix unread badge at fractional scaling.` Use the
`commit-message` skill for every one. Don't use Conventional Commits.

Before asking for a review, run
`tools/check-commits <base> tools/check`.

## Code style

- Match the surrounding code. Fix bad style in its own commit.
- Use clear names that are easy to grep for.
- Prefer code that needs no comment. A comment explains a non-obvious
  "why" on a line of its own, and never describes the change being made.
- Don't cite line numbers; name the symbol.
- Avoid duplicated logic, above all where security is involved.
- Add a dependency only if it is well maintained, compatible with
  Apache-2.0 and worth its cost. Pin it in the lockfile.

## Stop and ask when

- a change touches login, sessions, permissions, updates or signing
- web content would gain a new privilege
- stored settings or a server contract would change shape
- a platform limit forces a visible compromise
- existing tests fail for reasons you can't explain

Don't weaken a security setting, skip a test, disable a lint rule or
hide a UI element to get past a problem.

## Learn more

- [Commit discipline](https://zulip.readthedocs.io/en/latest/contributing/commit-discipline.html)
- [Reviewing code](https://zulip.readthedocs.io/en/latest/contributing/code-reviewing.html)
- [Testing philosophy](https://zulip.readthedocs.io/en/latest/testing/philosophy.html)
- [AI use policy](https://zulip.readthedocs.io/en/latest/contributing/contributing.html#ai-use-policy-and-guidelines):
  a person must understand and test what they submit.
