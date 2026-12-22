# MantaSH

![MantaSH wings logo](assets/wings/mantash.png)

[中文](README.md)

**MantaSH** is a native SSH workspace built with Rust and GPUI. Use local shells, connect over SSH, manage and edit files over SFTP, and monitor Linux hosts in one window.

[![Checks](https://github.com/realmx/mantash/actions/workflows/ci.yml/badge.svg)](https://github.com/realmx/mantash/actions/workflows/ci.yml) [![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

![SSH workspace with gateway logs above the SFTP file browser and resource usage and network traffic on the right](assets/screenshots/en/ssh-workspace.png)

*SSH workspace in the Night theme, shown with sample data.* [See split panes, editing, uploads and settings](#screenshots)

## Install

Install on macOS with Homebrew. Repeating the command when the latest version is installed only reports that no upgrade is needed; update with `brew upgrade --cask mantash`.

```sh
brew install realmx/taps/mantash --cask
```

Alternatively, download the package for your architecture from [GitHub Releases](https://github.com/realmx/MantaSH/releases). On macOS, open the DMG and drag the app into Applications; on Windows, run the installer.

| Platform | Architecture | Release package |
|---|---|---|
| macOS | Apple Silicon | `MantaSH-X.Y.Z-macos-arm64.dmg` |
| macOS | Intel | `MantaSH-X.Y.Z-macos-x64.dmg` |
| Windows | x86 | `MantaSH-X.Y.Z-windows-x86-setup.exe` |
| Windows | x64 | `MantaSH-X.Y.Z-windows-x64-setup.exe` |
| Windows | ARM64 | `MantaSH-X.Y.Z-windows-arm64-setup.exe` |

`X.Y.Z` is the release tag version; every package has a `.sha256`. macOS packages are ad-hoc signed and not notarized. Gatekeeper may block first launch: verify the source and use the system's Open Anyway steps in the [user guide](docs/user-guide.md), without disabling security checks. Windows installers are unsigned and may prompt SmartScreen; Windows installation and runtime have not been verified on hardware. No portable ZIP is provided.

## Capabilities

- Local PTY terminals, tabs and shell integration; each local tab supports up to ten horizontal, vertical or mixed panes. SSH tabs cannot be split.
- SSH password authentication, host fingerprint verification, reconnection and locally encrypted credentials; searchable profiles with sorting, cloning, multiple selection and CSV import/export.
- SFTP browsing, copying, moving, renaming, deletion, uploads, downloads and background transfers; text editing up to 8 MB with strict encoding, in-session drafts and undoable basic formatting.
- Shared SSH command history with search, copy, fill and explicit execution; Linux resource, process and port details, with confirmation before terminating a process.
- Chinese and English, light and dark themes, system appearance, fonts, workspace restoration and updates that download, verify and install after confirmation.

See [features and scope](docs/features.md) and the [user guide](docs/user-guide.md) for all entry points and limits. SSH uses password authentication only. Legacy RSA host key support is configured but has not been verified against a legacy server. Directory uploads, automatic transfer resumption and editor draft recovery after restart are not available.

## Get Started

The first launch opens a local shell. Use the terminal button for another local tab, or the server icon to open Hosts and add an SSH profile. Verify the host fingerprint through a trusted channel on first connection and whenever it changes. Each SSH tab has its own terminal, file panel below and system overview on the right. Focus mode temporarily hides these panels or enlarges the active pane in a split local tab.

Use `Cmd+K` (`Ctrl+Shift+K` on Windows) to switch sessions or connect once with `user@host:port`. The SSH input lock leaves file operations available. The host library can preview and import connection details from a manually selected trial `hosts.sqlite3` without passwords or trust records.

Profiles support five-column CSV import/export: `name,host,port,username,password`. **Exported passwords are plaintext. Treat the CSV as sensitive.** On restart, local tabs start new shells, SSH requires manual reconnection, and editor drafts are not retained. See the [user guide](docs/user-guide.md).

## Screenshots

**Local split panes.** Check Git changes and test output on the left while following the web server and background worker on the right.

![A local tab split into three terminals, each labeled with its working directory](assets/screenshots/en/local-workspace.png)

**Remote editing.** Open `gateway.toml` from the SSH workspace above and check its path, encoding and line numbers.

![Remote configuration editor with UTF-8 encoding, Format, Discard draft and Save controls](assets/screenshots/en/ssh-editor.png)

**Batch uploads.** Review names and sizes and remove individual files before uploading. Overwriting existing files is off by default.

![Six files in the upload confirmation dialog with the overwrite option unchecked](assets/screenshots/en/ssh-transfer.png)

**Settings.** Adjust interface and terminal text sizes independently and preview the terminal font.

![Night theme and English selected, with a 14 px interface, 12 px Menlo terminal and zsh](assets/screenshots/en/settings-version.png)

The native GPUI interface was rendered offscreen on macOS with isolated sample data. Click an image to view it at 2× resolution. [Rendering and verification notes](docs/acceptance.md#readme-原生截图)

## Development and Releases

Building from source requires Rust 1.89 or newer and the native C/C++ toolchain for your platform; the first build downloads dependencies. See [development](docs/development.md) for platform setup.

```sh
git clone https://github.com/realmx/MantaSH.git
cd MantaSH
cargo run --locked
```

Required checks, targeted tests and isolated native QA are documented in [development](docs/development.md#必做检查). `Cargo.toml` remains the source version baseline. Source changes pushed to `master` trigger version tagging and release dispatch; documentation-only updates are skipped. See the [release guide](docs/release.md) for version rules, signing and packaging.

## Documentation and License

The [documentation index](docs/README.md) links the user guide, development, architecture, data, platform and acceptance records. See also the [contribution guide](CONTRIBUTING.md). MantaSH is licensed under [GPL-3.0-or-later](LICENSE); third-party licenses are listed in the [third-party notices](THIRD_PARTY.md).
