# Zulip desktop, built on Tauri

[![Build status](https://github.com/shubham-padia/zulip-desktop-tauri/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/shubham-padia/zulip-desktop-tauri/actions/workflows/ci.yml?query=branch%3Amain)
[![Zulip community chat](https://img.shields.io/badge/zulip-join_chat-brightgreen.svg)](https://chat.zulip.org/#narrow/channel/16-desktop)

An experimental rewrite of the
[Zulip desktop app](https://github.com/zulip/zulip-desktop) for macOS, Windows and
Linux. Like that app, it shows the web app of each of your
[Zulip](https://zulip.com) organizations. But it is built on
[Tauri](https://tauri.app), and uses the operating system's own web view instead of
shipping a copy of Chromium.
[zulip-desktop-electron-experimental](https://github.com/shubham-padia/zulip-desktop-electron-experimental)
is the same app, built on Electron.

This app is under development and is not ready for daily use. Until it is, use
the released app. Zulip's
[installation guide](https://zulip.com/help/desktop-app-install-guide) explains how
to get it.

An installed copy leaves the released app alone. It
[copies its organizations and settings](docs/architecture.md#people-who-come-from-zulip-desktop)
at the first start.

## Features

- Several organizations in one window, and several accounts on the same server
- Desktop notifications
- Unread counts in the tray, dock and taskbar
- Spell checker
- Automatic updates on macOS and Windows
- Settings that an [administrator](docs/managed-installations.md) can choose for
  everybody who uses a computer

[Known limits](docs/known-limits.md) lists what the app can't do.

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

## Reporting issues

Most of what you see in the app is the Zulip web app. If a problem also happens in
a browser, report it in the
[Zulip server and web app project](https://github.com/zulip/zulip/issues/new/choose).
Report other problems [in this project](https://github.com/shubham-padia/zulip-desktop-tauri/issues/new/choose).

## Contributing

Start with the [contributing guide](CONTRIBUTING.md). For questions, there is the
[#desktop channel](https://chat.zulip.org/#narrow/channel/16-desktop) of the
[Zulip community](https://zulip.com/development-community/).

These pages explain more:

- [Architecture](docs/architecture.md): how the parts of the app work together.
- [Managed installations](docs/managed-installations.md): choose organizations
  and settings for everybody who uses a computer.
- [Testing](docs/testing.md): run the tests, and understand why one fails.
- [Releasing](docs/releasing.md): make a release.

## License

Released under the [Apache 2.0 license](LICENSE).
