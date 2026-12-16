English | [Русский](BUILD.ru.md)

# Building and testing Itinavis

[Itinavis](../README.md) · [User guide](USER_GUIDE.md) · [Plugins](../PLUGINS.md)

## Run

Prepare [Windows](#windows), [macOS](#macos) or [Linux](#linux). From the repository root, build the debug plugins once for the current platform.

- Windows (PowerShell 7) - `./packaging/Build-Plugins.ps1`
- macOS and Linux (Terminal) - `python3 packaging/build.py plugins`

Start the application with `cargo run --locked -p itinavis-ui`.

Append `-- "path/to/folder"` to the Cargo command to choose a starting directory. After UI changes, repeat just the Cargo command. See [Local builds](#local-builds) for release builds, individual plugins and packaging.

## Local builds

Install [Rust with Cargo](https://rust-lang.org/tools/install/) 1.100 or later. Run the commands from the directory containing the workspace `Cargo.toml`. Use Python 3.9 or later for the macOS and Linux scripts.

```sh
rustc -vV
cargo --version
```

### Windows

Install [PowerShell 7](https://learn.microsoft.com/en-us/powershell/scripting/install/install-powershell-on-windows), Visual Studio Build Tools with **Desktop development with C++**, the Windows SDK and CMake. Check that `cmake --version` works and the Rust host ends in `windows-msvc`. If an older Rust installation takes precedence, use `Get-Command rustc,cargo -All` to check the paths. With rustup, put `$HOME\.cargo\bin` first on `PATH` and select an up-to-date MSVC toolchain.

### macOS

The [GPUI Kit requirements](https://gpui-kit.com/docs/installation/) specify macOS 15 or later. Run `xcode-select --install` if needed. Check the developer tools with `xcode-select -p` and Python with `python3 --version`.

In Terminal, check the `host` line from `rustc -vV`. Use `aarch64-apple-darwin` on Apple silicon and `x86_64-apple-darwin` on Intel. Build the app and plugins in the same shell for the same architecture. The packaging script uses the host architecture, so omit `--target`. The commands below work directly in zsh.

### Linux

On Ubuntu 24.04, install the packages below. On other distributions, install the equivalent development packages. To launch the GUI, use a graphical session with X11 or Wayland and a working Vulkan driver.

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libasound2-dev libfontconfig1-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev libssl-dev \
  libzstd-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libx11-xcb-dev \
  libclang-dev libudev-dev python3 xdg-utils
```

### Release build and launch

On all three platforms, close the copy you are rebuilding. Build the UI, CLI and native plugins, then check the plugin registry.

**macOS and Linux**

```sh
cargo build --locked --release -p itinavis-ui -p itinavis-cli
python3 packaging/build.py plugins --release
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
| SSH plugin | macOS/Linux - `python3 packaging/build.py plugins --release --name ssh`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name ssh`. |
| SFTP and its required SSH plugin | macOS/Linux - `python3 packaging/build.py plugins --release --name sftp`. Windows - `./packaging/Build-Plugins.ps1 -Release -Name sftp`. |
| Shared plugin SDK or host interface | Repeat the full release build above. |

For development, omit `--release` and `-Release`. The debug application loads `target/debug/plugins/`. After building those plugins once, run `itinavis-ui` from your IDE or use the [debug launch command](#run). Restart the app after updating plugins.

### Packaging

After the release build, run the following command only if you want a distributable archive.

- macOS and Linux - `python3 packaging/build.py package`. Add `--core-only` for a local build without optional plugins.
- Windows - `./packaging/Package.ps1`. Add `-CoreOnly` for the same option.

The scripts verify staged plugins against Cargo artifacts and write the archive and its `.sha256` file to `target/packages/`. Tagged releases include all supported plugins for Windows x64, Linux x64 and both Mac architectures.

- **Windows** - extract the ZIP and open `itinavis-ui.exe`.
- **macOS** - extract the `.tar.gz` in Finder and open `Itinavis.app`. Keep the plugins in `Itinavis.app/Contents/MacOS/plugins/`. To update this copy after a rebuild, package and extract it again.
- **Linux** - extract the `.tar.gz` and run `./itinavis-ui` from the extracted directory. Keep `plugins/` beside the executable.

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

Implement `FileSource` to add storage, `PreviewHandler` to register a stream format with `Viewer::register`, or `Analyzer` to add a scanner. Prepare the native libraries before running the test suite. Use `--offline` on macOS and Linux or `-Offline` on Windows with the build script if Cargo has already cached every dependency.

**macOS and Linux**

```sh
python3 packaging/build.py plugins
python3 packaging/check_dependencies.py
cargo test --locked --workspace --all-features
```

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

The S3 check includes a disk to S3 to SFTP round trip with SHA-256 verification. Local emulators cover protocol behavior. Production IAM policies, external certificates and network routes need separate verification.
