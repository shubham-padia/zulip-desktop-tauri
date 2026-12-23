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

## Contributing

[AGENTS.md](AGENTS.md) explains how the code is organized, how to run the app
and its checks, and what a commit should look like.
[docs/architecture.md](docs/architecture.md) explains how the parts of the app
work together.
[docs/testing.md](docs/testing.md) explains how to run the tests, and why one
fails.
[docs/releasing.md](docs/releasing.md) explains how a release is made.

Administrators can choose organizations and settings for everybody who uses a
computer. See [docs/managed-installations.md](docs/managed-installations.md).

## License

Apache License 2.0. See [LICENSE](LICENSE).
