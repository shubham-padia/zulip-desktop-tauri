# Releasing

## Make a release

1. Set the new version in `Cargo.toml` and `package.json`, and run
   `cargo check` to update `Cargo.lock`. A beta has a number after a
   hyphen, such as `1.2.0-1`. The installer for Windows accepts no other
   form. Add the notes to `changelog.md` in the same commit, under a heading
   such as `### v1.2.0 --2027-01-31`.
2. Merge that, then push a tag with the same version, such as `v1.2.0`.
3. The [release workflow](../.github/workflows/release.yml) builds the app
   for each system and makes a draft of the release on GitHub.
4. Install the app from the draft and try it on each system. Its notes
   come from `changelog.md`.
5. Publish the draft. This also
   [offers the release as an update](../.github/workflows/offer-update.yml).
   If its version is that of a beta, only people who chose beta updates get
   it. An older version than the newest one is offered to nobody, so a fix
   for an old version is safe to publish.

The first release must not be a beta. Until there is another version, an app
that doesn't get betas can't check for updates.

After you publish several releases at once, look at the runs of the workflow
that offers updates. GitHub skips a run if two others came after it. Run a
skipped one again.

To try a build without making a release, start the release workflow by
hand. Its files are attached to the run.

To build for your own system, run `pnpm tauri build`. The packages are in
`target/release/bundle/`. Such a copy never updates itself. It has no licenses in
it, so don't pass it on.

## What a release contains

| System                           | Files                | Updates itself                               |
| -------------------------------- | -------------------- | -------------------------------------------- |
| macOS 14 or later, Apple silicon | `.dmg`               | Yes                                          |
| macOS 14 or later, Intel         | `.dmg`               | Yes                                          |
| Windows, x64                     | `-setup.exe`, `.msi` | Yes                                          |
| Debian 12, Ubuntu 22.04 or later | `.deb`               | No, it only says that there is a new version |
| Fedora 44 or later               | `.rpm`               | No, it only says that there is a new version |

A release also has `.app.tar.gz` and `.sig` files and `updates.json`, which
are for the updater.

Each package has the license of the app in it, and
`third-party-licenses.txt` with those of the Rust and JavaScript packages,
the icons and the fonts that it contains. `tools/release.ts write-licenses`
makes that file. When you add an icon set or a font, add its license there.

## How the app updates itself

The app looks for a new version when it starts and every six hours. It
downloads the update in the background and installs it when the user quits
or chooses to restart. People can turn this off in the settings, and
administrators can do so for [managed
installations](managed-installations.md).

Some copies of the app can't be replaced without a question from the
system: those from the `.msi`, and on macOS those that another user
installed. The app only offers the new version to these users. If an update
could not be installed, the app says so once and doesn't try the same
version again by itself.

The `updates` release on GitHub holds `stable.json` and `beta.json`, which
name the newest version and its files. The app installs a file only if it
was signed with the updater's key for exactly that version.

## Set up a repository

The repository needs a variable:

| Variable             | Value                    |
| -------------------- | ------------------------ |
| `UPDATER_PUBLIC_KEY` | The updater's public key |

It also needs an environment named `release` with two secrets:

| Secret                         | Value                                |
| ------------------------------ | ------------------------------------ |
| `UPDATER_PRIVATE_KEY`          | The private key for the same updater |
| `UPDATER_PRIVATE_KEY_PASSWORD` | The password of that key             |

**Whoever can use this environment can sign an update for everyone.** Let
only tags named `v*` use it, require the approval of a maintainer for each
run, and add a rule for tags so that only maintainers can push `v*`. Only
the job that signs the finished files can read the key. A trial build
doesn't run that job.

Make the key with `pnpm tauri signer generate`, and keep a copy of it
somewhere safe. **If the key is lost, installed copies of the app can never
update again.** If it leaks, whoever has it can sign updates.

### Sign the app for macOS

Until you set this up, releases work, but macOS
[warns people about the app](installing.md#macos). You need a "Developer ID
Application" certificate from Apple. Make an environment named `apple` that
only tags named `v*` can use, with these secrets:

| Secret                       | Value                                                                             |
| ---------------------------- | --------------------------------------------------------------------------------- |
| `APPLE_CERTIFICATE`          | The certificate with its key, exported as a `.p12` file and encoded with `base64` |
| `APPLE_CERTIFICATE_PASSWORD` | The password of that file                                                         |
| `APPLE_ID`                   | The email address of the Apple account                                            |
| `APPLE_PASSWORD`             | An [app-specific password](https://support.apple.com/102654) of that account      |
| `APPLE_TEAM_ID`              | The ID of the team that the certificate belongs to                                |

Then set the variable `APPLE_SIGNING_IDENTITY` of the repository to the name of
the certificate, such as `Developer ID Application: Example (ABCDE12345)`. From
then on, Apple also checks each release, and the workflow stops if the app isn't
signed and notarized. See
[Tauri's guide](https://v2.tauri.app/distribute/sign/macos/) for the details.

## Not set up yet

- **Signing for Windows.** Windows warns people about the installers, and
  [some computers refuse them](installing.md#windows). It needs a code signing
  certificate or Azure Artifact Signing. See
  [Tauri's guide](https://v2.tauri.app/distribute/sign/windows/).

- **Signing for Fedora.** Since Fedora 45, `rpm` refuses a package without a
  signature. `dnf install` still takes one that the user has downloaded. Tauri
  signs the package if `TAURI_SIGNING_RPM_KEY` has a GPG key, which users then
  have to import.

- **An AppImage, for other Linux distributions.** It has its own copy of
  WebKitGTK, and the pages of organizations in it are not [isolated from the
  user's files](architecture.md#isolation-of-pages-on-linux). Before a release
  can have one:

  - its pages have to be isolated, on a system that allows that;
  - somebody has to release the app again soon after each security fix of
    WebKitGTK, because updates of the system don't reach the copy.

- **Other ways to install that zulip-desktop has:** an APT repository, Snap,
  Flathub and Homebrew.
