# Zulip desktop, built on Tauri

A desktop app for [Zulip](https://zulip.com), the organized team chat.
It shows each of your Zulip organizations in one window, and adds what a
browser tab can't: native notifications, unread counts in the dock,
taskbar and tray, and a menu with keyboard shortcuts.

Like [zulip-desktop](https://github.com/zulip/zulip-desktop), this app
wraps the web app that each Zulip server provides. It uses
[Tauri](https://tauri.app) and the operating system's own web view
instead of shipping a copy of Chromium.

This app is under development and is not ready for daily use.

## Run the app from source

You need:

- [Node.js](https://nodejs.org/) 22.18 or later and
  [pnpm](https://pnpm.io/installation).
- [Rust](https://rustup.rs/), installed with rustup. It gets the right version
  by itself.
- [What Tauri needs](https://v2.tauri.app/start/prerequisites/) on your system.
  On Debian and Ubuntu, also install `libxss-dev`.
- [uv](https://docs.astral.sh/uv/), for the checks of commit messages and scripts.

```bash
git clone https://github.com/shubham-padia/zulip-desktop-tauri
cd zulip-desktop-tauri
pnpm install
pnpm build:bridge
pnpm tauri dev -- -- --profile=test
```

The first start takes some minutes. Connect to an organization that you use, or to
`localhost:9991`, a
[development server](https://zulip.readthedocs.io/en/latest/development/overview.html)
of Zulip.

With `--profile`, the app has its own data. Without it, the app imports the
organizations of an installed zulip-desktop.

## Documentation

- [Architecture](docs/architecture.md): how the parts of the app work together.
- [Managed installations](docs/managed-installations.md): choose organizations
  and settings for everybody who uses a computer.
- [Known limits](docs/known-limits.md): what the app can't do.
- [Testing](docs/testing.md): run the tests, and understand why one fails.
- [Releasing](docs/releasing.md): make a release.

## Contributing

[AGENTS.md](AGENTS.md) explains how the code is organized, the checks, the rules
for the code and what a commit should look like. They follow
[Zulip's contributor guide](https://zulip.readthedocs.io/en/latest/contributing/contributing.html).

For questions, there is the
[#desktop channel](https://chat.zulip.org/#narrow/channel/16-desktop) of the Zulip
community.

## License

Apache License 2.0. See [LICENSE](LICENSE).
