English | [Русский](BUILD.ru.md) | [简体中文](BUILD.zh.md)

# Building and testing Itinavis

[Itinavis](../README.md) · [User guide](USER_GUIDE.md) · [Plugins](../PLUGINS.md)

## Run

Prepare [Windows](#windows), [macOS](#macos) or [Linux](#linux). From the repository root, build the debug plugins once for the current platform.

- Windows (PowerShell 7) - `./packaging/Build-Plugins.ps1`
- macOS and Linux (Terminal) - `uv run packaging/build.py plugins`

Start the application with `cargo run --locked -p itinavis-ui`.

Append `-- "path/to/folder"` to the Cargo command to choose a starting directory. After UI changes, repeat just the Cargo command. See [Local builds](#local-builds) for release builds, individual plugins and packaging.

## Local builds

Install [Rust with Cargo](https://rust-lang.org/tools/install/) 1.100 or later and [uv](https://docs.astral.sh/uv/getting-started/installation/). Run the commands from the directory containing the workspace `Cargo.toml`. On all three platforms, `uv run` reads the Python version and dependencies from each script and manages the environment automatically.

```sh
rustc -vV
cargo --version
uv --version
```

### Windows

Install [PowerShell 7](https://learn.microsoft.com/en-us/powershell/scripting/install/install-powershell-on-windows), Visual Studio Build Tools with **Desktop development with C++**, the Windows SDK and CMake. Check that `cmake --version` works and the Rust host ends in `windows-msvc`. If an older Rust installation takes precedence, use `Get-Command rustc,cargo -All` to check the paths. With rustup, put `$HOME\.cargo\bin` first on `PATH` and select an up-to-date MSVC toolchain.

### macOS

The [GPUI Kit requirements](https://gpui-kit.com/docs/installation/) specify macOS 15 or later. Run `xcode-select --install` if needed. Check the developer tools with `xcode-select -p`.

In Terminal, check the `host` line from `rustc -vV`. Use `aarch64-apple-darwin` on Apple silicon. Build the app and plugins in the same shell for the same architecture. The packaging script uses the host architecture, so omit `--target`. The commands below work directly in zsh.

### Linux

On Ubuntu 24.04, install the packages below. On other distributions, install the equivalent development packages. To launch the GUI, use a graphical session with X11 or Wayland and a working Vulkan driver.

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libasound2-dev libfontconfig1-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev libssl-dev \
  libzstd-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libx11-xcb-dev \
  libclang-dev libudev-dev xdg-utils
```

### Release build and launch

On all three platforms, close the copy you are rebuilding. Build the UI, CLI and native plugins, then check the plugin registry.

**macOS and Linux**

```sh
cargo build --locked --release -p itinavis-ui -p itinavis-cli
uv run packaging/build.py plugins --release
./target/release/itinavis-cli plugins
./target/release/itinavis-ui
```

**Windows**

```powershell
cargo build --locked --release -p itinavis-ui -p itinavis-cli
./packaging/Build-Plugins.ps1 -Release
./target/release/itinavis-cli.exe plugins
./target/release/itinavis-ui.exe
```

The Windows executables have an `.exe` suffix. The script puts `.dll` (Windows), `.dylib` (macOS) or `.so` (Linux) files in `target/release/plugins/`. A plain Cargo build does not stage these files. The `pdf` and `compat` plugins are Windows-only. You can also check loaded modules in **Settings > Plugins**.

### What to rebuild

| Change | Release command |
| --- | --- |
| UI or a built-in module, including files, terminal and batch rename | `cargo build --locked --release -p itinavis-ui` |
| CLI | `cargo build --locked --release -p itinavis-cli` |
| SSH plugin | macOS/Linux - `uv run packaging/build.py plugins --release --name ssh`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name ssh`. |
| SFTP and its required SSH plugin | macOS/Linux - `uv run packaging/build.py plugins --release --name sftp`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name sftp`. |
| Shared plugin SDK or host interface | Repeat the full release build above. |

For development, omit `--release` and `-Release`. The debug application loads `target/debug/plugins/`. After building those plugins once, run `itinavis-ui` from your IDE or use the [debug launch command](#run). Restart the app after updating plugins.

### Packaging

After the release build, run `uv run packaging/build.py package`. The script checks the plugins against Cargo artifacts and writes the packages and SHA-256 sums to `target/packages/`. Run `uv run packaging/test_packages.py -v` to test the packaging scripts on any platform.

- **Windows x64** - install .NET SDK 8 or later and check `dotnet --list-sdks`. On the first run, the script downloads WiX 5.0.2, its extensions and the DTF libraries for the embedded wizard from NuGet to `target/release/wix/`. Subsequent builds reuse the local tools. Building the wizard also requires the Windows .NET Framework 4.x C# compiler. The portable ZIP takes `vcruntime140.dll` from the Visual Studio x64 redistributable directory. Set `VCToolsRedistDir` to override detection via `vswhere`. MSI setup offers the Microsoft x64 runtime download when needed. The PowerShell wrapper `./packaging/Package.ps1` runs the same command through uv. Verification extracts the MSI without installing it and runs the CLI from the portable ZIP to check its profile.
- **macOS ARM64** - uv prepares `dmgbuild`, `ds-store` and `mac-alias` from the metadata in `packaging/build.py`. The script signs the application ad hoc and builds one DMG for all languages. AppKit draws the arrow and sets the system folder icon on the **Applications** alias. The script mounts the image and checks the signature, plugins, Finder window layout, alias name, icon and destination (`/Applications`). Developer ID signing and Apple notarization require separate steps.
- **Linux x64** - on Debian or Ubuntu install `squashfs-tools` and `patchelf`. Run `uv run packaging/build.py package`. The script downloads the [AppImage runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108), verifies SHA-256 and runs the image without FUSE. For offline packaging set `ITINAVIS_APPIMAGE_RUNTIME` to the path of the pinned `runtime-x86_64` file.

For a local build without optional plugins, add `-CoreOnly` in PowerShell or `--core-only` with `uv run`. Releases include all supported plugins.

### Signing packages

1. On Windows, packaging signs the MSI with a build-specific self-signed Itinavis certificate before computing SHA-256. To reuse a code signing certificate with a private key in `CurrentUser\My`, set `ITINAVIS_CERT_THUMBPRINT` to its thumbprint. Inspect **Properties > Digital Signatures**. A self-signed certificate does not establish public trust.
2. Build all platforms with the same 32-byte `packaging/update.pub`. Only the publishing host needs its Ed25519 private key. Keep a secure backup of `private/update.key` or supply its Base64 contents as `ITINAVIS_UPDATE_KEY`. For Actions, configure that secret for the release job. Never include it in a build, archive or commit. For an independent distribution, remove the public key in your fork and run `uv run packaging/signing.py init` once before building. Existing clients only accept their original key.
3. Each update signature covers the final file's SHA-256 checksum line (lowercase hex, two spaces, exact filename, LF). To verify an existing signature, place the binary `.sig` file alongside the package and run `uv run packaging/signing.py verify PATH_TO_PACKAGE`. This requires only the public key. A changed filename, content or signature must fail.

## Release a tag

The tag must match the workspace version, for example `v0.5.0`. Use an annotated tag to supply release notes. Pushing a new `v*` tag triggers the [workflow](../.github/workflows/ci.yml) from the tagged commit. Branch pushes and pull requests do not trigger it.

### How the app selects a release

1. For a stable release, use a plain `vX.Y.Z` tag and the title `Itinavis X.Y.Z` generated by the publisher. Put release notes in the description. The client also accepts an empty title or the matching version number, with optional `Itinavis `, `v` and ` Stable` or ` (Stable)` markers. Other titles, drafts, prereleases and releases with only preview builds are excluded.
2. At startup, every four hours and on demand, the client queries the alternative source’s signed index and [published releases](https://github.com/Vitalick/itinavis/releases) in parallel. Each connection has a two-second timeout. The check has a 20-second deadline. If one source fails, the other can still supply an update. The client picks the highest verified stable version across branches. A backport published later cannot replace a newer release.
3. Keep the exact `Itinavis-X.Y.Z-stable-<target>.<extension>` filename and its `.sig` companion. For example, the portable Windows archive ends in `.portable.zip`. The app checks the signature against the asset's SHA-256 digest and filename before choosing a source. It verifies the downloaded bytes again before installation.

### Prepare the alternative update source

1. On the publishing host, collect the three platform bundles for an annotated stable tag and configure the signing key as described above. Run `uv run packaging/distribute.py website v0.5.0` with the actual tag. This command only prepares local files.
2. Keep the previous version folders under `target/releases/updates/`. The command verifies their signatures and rejects changes to an existing version. In `index.json` (schema 2), each entry lists only `version` and `branch`, for example `0.5.0` and `0.5.x`.
3. Check `v0.5.0/metadata.json` (schema 1) beside the four packages. It contains the version, branch, release notes and an `assets` list with each filename, size in bytes and SHA-256 digest. The command takes `notes.en`, `notes.ru` and `notes.zh` from the tag's underlined **Changes since v…**, **Изменения с v…** and **自 v… 以来的更改** sections. Check all three texts. GitHub retains a single release description.
4. Each JSON file and package has a detached `.sig` signature. Run `uv run packaging/signing.py verify target/releases/updates/index.json target/releases/updates/v0.5.0/metadata.json`. Serve this directory over HTTPS at `/updates/`. Upload the version folders first, then switch `index.json` and `index.json.sig` together. Serve the original bytes with successful GET responses. Directory listings are unnecessary.
5. Inspect the request log. The app fetches `index.json` and its signature. For a newer release it also fetches `metadata.json`, its signature and the package signature for the current OS and architecture. There are no requests to the installer itself until installation is confirmed. During installation check the size and signature of the downloaded file.
6. Repeat with an older installation. The app fetches the latest stable version's metadata and verifies the signature, version and branch before offering a package. It compares both sources and prefers the alternative source on a tie. If the download fails, GitHub can supply the exact same version, size and signature.

### Run a build manually on GitHub

Leave `TAG_APPROVAL_ENABLED` unset. When you push a tag, GitHub skips all jobs without allocating a runner. A skipped run has no approval button. Start a separate run when you are ready.

1. Open [Actions > Build and verify Itinavis](https://github.com/Vitalick/itinavis/actions/workflows/ci.yml) and click **Run workflow** above the run list.
2. Keep the default branch (`master`) selected for the workflow. Enter the tag already on GitHub in **Existing release tag (e.g. v0.5.0)**.
3. Under **Build target**, choose `windows`, `linux`, `macos` or `all` (the default).
4. For a build only, leave **Publish after all three builds pass** unchecked. To publish a release, select `all` and check that box. Click **Run workflow**.

If the button is missing, check that Actions is enabled, you have write access and the default branch contains [`workflow_dispatch`](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow). Manual runs use `manual-build` and require no `tag-approval` setup.

The workflow uses standard GitHub-hosted runners. [GitHub provides free compute for public repositories](https://docs.github.com/en/billing/concepts/product-billing/github-actions). Private repositories draw on the owner's included allowance and may incur charges beyond it.

### Approve a build on GitHub

Use this option to approve **all three builds and publication** in one step after pushing a tag.

GitHub Free does not offer **Environments** in private repositories. Pro and Team support environments there, but **Required reviewers** are [available only in public repositories](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments) on these plans. If this option is missing, leave `TAG_APPROVAL_ENABLED` unset and use the manual steps above.

1. As a repository admin, open **Settings > Environments**. Select `tag-approval` or click **New environment**, enter `tag-approval` and click **Configure environment**.
2. Enable **Required reviewers** and add your account. To approve your own tags, leave **Prevent self-review** unchecked. Click **Save protection rules**.
3. Only after saving the rule, open **Settings > Secrets and variables > Actions > Variables**. Click [**New repository variable**](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-variables#creating-configuration-variables-for-a-repository), set **Name** to `TAG_APPROVAL_ENABLED` and **Value** to `true`, then click **Add variable**.
4. Push a new tag. Under **Actions > Build and verify Itinavis**, open the waiting run. Click [**Review deployments**](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/review-deployments), select `tag-approval` and click **Approve and deploy**. The first job waits for approval before taking a runner. Publication follows successful builds and checks.

**Remove the variable before disabling the rule or deleting the environment.** With the variable set to `true` and no protection rule, a new tag can trigger builds and publication automatically.

### Build locally without hosted runners

Use the local prerequisites above and Docker Desktop in Linux container mode on Windows. Leave `TAG_APPROVAL_ENABLED` unset or leave the protected tag run unapproved. Fetch the same trusted tag on both machines. The tool builds an isolated copy from the tag, including plugins. Local edits are excluded.

On Windows, build Windows x64 with MSVC and Linux x64 in Docker.

```powershell
git fetch origin tag v0.5.0
uv run packaging/distribute.py build v0.5.0 --platform windows-linux
```

On an Apple silicon Mac, build for macOS. The script uses uv to prepare the [DMG tools](#packaging).

```sh
git fetch origin tag v0.5.0
uv run packaging/distribute.py build v0.5.0 --platform macos
```

Copy `target/releases/v0.5.0/v0.5.0-aarch64-apple-darwin.zip` from the Mac into the same folder on Windows. Leave it zipped. For a single rebuild choose `--platform windows`, `linux` or `macos`. Linux also builds natively on Linux x64.

On the publishing computer, configure the [signing key](#signing-packages) and run the offline check before publishing.

```powershell
uv run packaging/distribute.py verify v0.5.0
gh auth login
uv run packaging/distribute.py publish v0.5.0
```

Both commands check the commit, package formats and SHA-256 sums in the build bundles. Use `--macos PATH` for a Mac bundle in another folder.

- `verify` signs all four packages in a temporary directory, verifies each signature with `packaging/update.pub` and reports `4 update signatures`. It leaves the bundles unchanged and does not contact GitHub.
- To check existing signatures, run `uv run packaging/distribute.py verify v0.5.0 --signed-packages PATH` with a directory containing the four packages and their four `.sig` files. This needs only the public key. A missing or invalid signature stops the check without signing anything.
- `publish` requires the remote tag and GitHub CLI with write access. It signs and verifies the packages again, creates or updates a draft, then automatically downloads all eight files. It verifies the signatures and compares the files with the local copies before making the release public. A failed check leaves the draft unpublished. Existing published releases are protected. A tag such as `v0.5.0-rc.1` produces a preview.

## Components and tests

The host lives in `crates/`, the SDK in `sdk/`, built-in plugins in `internal_plugins/` and separately installed plugins in `plugins/`. See the [plugin guide](../PLUGINS.md) for metadata, translations, settings and dependencies.

| Crate | Responsibility |
| --- | --- |
| `itinavis-ui` | GPUI Kit window, keyboard commands, transfer panel, preferences and terminal display. |
| `itinavis` | Recursive pane layout and translations. |
| `itinavis-config` | Configuration files, atomic writes and folder bookmarks. |
| `itinavis-files` / `itinavis-files-ui` | File sources, file operations, virtualized lists, filters and navigation. |
| `itinavis-ssh-client` / `itinavis-ssh-api` | Client adapter and shared SSH types. |
| `itinavis-ssh-plugin` / `itinavis-ssh` | SSH authentication, commands and interactive PTY channels. |
| `itinavis-sftp-plugin` | Remote file access over SSH. |
| `itinavis-s3-plugin` / `itinavis-s3` | Signed S3 requests and object key projection into file panes. |
| `itinavis-import-plugin` / `itinavis-sql-plugin` | INI settings and XML profile import, and read-only database queries. |
| `itinavis-ftp` / `itinavis-webdav` / `itinavis-rclone` | FTP, FTPS, WebDAV, HTTP and external storage. |
| `itinavis-terminal-local` | Local shells, pipes, network connections and serial devices. |
| `itinavis-cli` | Command line, synchronization plans, monitoring and scheduled jobs. |
| `itinavis-plugins` / `itinavis-plugin-sdk` | Runtime registry and SDK for executable plugins. |
| `itinavis-table-plugin` / `itinavis-web-plugin` | CSV, TSV, JSON Lines and JS/CSS formatting. |
| `itinavis-terminal` | Terminal color schemes and text styles for the visible screen. |
| `itinavis-viewer-sdk` / `itinavis-markdown-plugin` | Preview protocol and Markdown outline. |
| `itinavis-viewer` / `itinavis-viewer-ui` | Stream previews, external viewers, Windows plugin host and preview pane. |
| `itinavis-analysis` | Analyzer interface, progress, cancellation and directory size calculation. |

Each module in [the translation catalog](../crates/itinavis/locales/) has three files, `en.yml`, `ru.yml` and `zh.yml`. Use the same nested YAML keys in all three. For example, `label("search.content.regex")` reads `search` → `content` → `regex` in the `search/` module. Only the YAML keys form the lookup path. Keep saved identifiers separate from translation keys. Run `cargo test -p itinavis --test locales` to check the catalog.

Implement `FileSource` to add storage, `PreviewHandler` to register a stream format with `Viewer::register`, or `Analyzer` to add a scanner. Prepare the native libraries before running the test suite. Use `--offline` on macOS and Linux or `-Offline` on Windows with the build script if Cargo has already cached every dependency.

**macOS and Linux**

```sh
uv run packaging/build.py plugins
uv run packaging/check_dependencies.py
cargo test --locked --workspace --all-features
```

To check directory aliases on APFS, run `cargo build --locked -p itinavis-cli` and then `uv run testing/check_disk_usage.py /`. The script compares the CLI totals with a separate scan that visits each device and inode pair once per directory. Logical bytes, file counts and folder counts should match. Check the skipped counts and allow for files changing between passes. On Linux, pass a test tree with two bind mounts of the same directory in place of `/`.

**Windows**

```powershell
./packaging/Build-Plugins.ps1
./packaging/Test-PluginBoundary.ps1
cargo test --locked --workspace --all-features
```

On Windows, run local protocol checks from the repository with PowerShell 7.3 or later, Docker running Linux containers and the Cargo dependencies already downloaded. The Azure and GCS checks also need rclone on PATH. The first run downloads images and some test servers install Debian packages. The scripts use temporary credentials, publish ports on loopback and remove the test containers on exit.

```powershell
./testing/docker/Test-Protocols.ps1
./testing/docker/Test-Protocols.ps1 -Service S3,OpenSSH
./testing/docker/Test-OpenSSH.ps1 -WithUI
```

On Windows, `-WithUI` also tests scrollback in local Windows PowerShell through ConPTY and in an SSH session. The test waits for the prompt after 200 numbered lines, replays wheel and trackpad events in both directions and checks the visible lines at system speed, 50%, 150% and after reset. Compare physical gestures with Windows Terminal separately.

The S3 check includes a disk to S3 to SFTP round trip with SHA-256 verification. Local emulators cover protocol behavior. Production IAM policies, external certificates and network routes need separate verification.
