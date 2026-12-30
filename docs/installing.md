# Installing

Download the file for your system from the
[releases](https://github.com/shubham-padia/zulip-desktop-tauri/releases).

| System                           | File                            |
| -------------------------------- | ------------------------------- |
| macOS 14 or later, Apple silicon | `_aarch64.dmg`                  |
| macOS 14 or later, Intel         | `_x64.dmg`                      |
| Windows, x64                     | `_x64-setup.exe`                |
| Debian 12, Ubuntu 22.04 or later | `_amd64.deb` or `_arm64.deb`    |
| Fedora 44 or later               | `.x86_64.rpm` or `.aarch64.rpm` |

The `.msi` file is for administrators who install the app for everybody who
uses a computer.

The releases are not signed with a certificate from Apple or Microsoft yet. So
macOS and Windows can't tell who made the app, and warn you about it. Only
continue if you got the file from the page above. With the
[GitHub CLI](https://cli.github.com/), you can check that a file was built from
this repository:

```bash
gh attestation verify FILE --repo shubham-padia/zulip-desktop-tauri
```

## macOS

1. Open the `.dmg` file and drag the app to the Applications folder.
2. Open the app. macOS says that it could not verify it. Close that message.
3. Open System Settings > Privacy & Security, scroll down to Security, and click
   "Open Anyway". The button is there for about an hour.
4. Confirm it, and enter your password.

See [Apple's guide](https://support.apple.com/102445). On a computer that an
organization manages, the administrator may not allow this.

## Windows

If Windows says that it protected your PC, click "More info" and then "Run
anyway".

Smart App Control, which is on for some computers with Windows 11, blocks the
app, and has
[no exception for a single app](https://support.microsoft.com/en-us/windows/smart-app-control-overview-285ea03d-fa88-4d56-882e-6698afdb7003).
Don't turn it off for this app. Use Zulip in the browser there until the app is
signed.

## Linux

Install the package with the package manager, which also installs what the app
needs:

```bash
sudo apt install ./FILE.deb
sudo dnf install ./FILE.rpm
```
