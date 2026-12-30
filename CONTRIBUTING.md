# Contributing

Bug reports, ideas and pull requests are welcome.
[Zulip's contributor guide](https://zulip.readthedocs.io/en/latest/contributing/contributing.html)
also applies here. This page only has what is different for this app.

## Ask a question

Ask in the [#desktop channel](https://chat.zulip.org/#narrow/channel/16-desktop) of
the [Zulip community](https://zulip.com/development-community/).

## Report a problem

First try the same thing in a browser. Zulip's server sends everything inside of
an organization's page, so a problem that also happens in a browser belongs in the
[Zulip server and web app project](https://github.com/zulip/zulip/issues/new/choose).

Otherwise, look for it in the [issues of this app](https://github.com/shubham-padia/zulip-desktop-tauri/issues),
and [open a new one](https://github.com/shubham-padia/zulip-desktop-tauri/issues/new/choose) if
nobody has reported it. Problems of the released Zulip app belong in
[zulip-desktop](https://github.com/zulip/zulip-desktop/issues).

[zulip-desktop-electron-experimental](https://github.com/shubham-padia/zulip-desktop-electron-experimental)
builds the same app on Electron. If you can, say whether it has the problem too.

## Change the code

1. [Run the app from source](README.md#run-the-app-from-source).
2. For a new feature or a change to the design, first discuss it in an issue or in
   #desktop.
3. Read [AGENTS.md](AGENTS.md). It has the rules for the code and the commits, for
   people as well as for AI agents.
4. Run `tools/check`. [Testing](docs/testing.md) explains
   the other tests.
5. [Review your own work](https://zulip.readthedocs.io/en/latest/contributing/code-reviewing.html#how-to-review-code),
   and open a pull request. Name the systems that you tested on.

If you use AI, follow
[Zulip's policy](https://zulip.readthedocs.io/en/latest/contributing/contributing.html#ai-use-policy-and-guidelines).
You have to understand and test what you submit.
