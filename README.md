English | [Русский](README.ru.md)

# Itinavis

Itinavis is a concept for a desktop workspace that brings file management, terminal sessions, and disk usage analysis together. Browse local folders, servers, and cloud storage in one window, then act on the current location or selection.

- **File workspace.** Use a familiar single-pane file browser or arrange independent panes side by side. Each pane has its own location, view, and controls.
- **Connections and terminal.** Use an SSH connection to browse files over SFTP and open a shell in the current folder when the server allows it. FTP and S3-compatible storage are additional file sources.
- **Search and disk usage.** Find files, calculate a folder's size in the file list, or analyze selected folders or a disk in the background. Follow progress and results in the same workspace.
- **Extensibility.** The workspace is designed to accept new features, storage connectors, and analyzers as separate Rust crates through small, shared interfaces. Installable plugins are a future possibility.

For example, you could open a server folder beside a local folder, inspect the server folder in a terminal, transfer files, and check how much space the local copy takes.

The project is at the concept stage. Local design notes and other private materials belong in the Git-ignored `private/` directory.

## Cargo workspace

The root `Cargo.toml` includes packages under `crates/`. The initial four packages are scaffolded. `itinavis-ui` is the desktop executable, with `main` in `crates/itinavis-ui/src/main.rs`. All other packages are libraries.

| Package | Directory | Responsibility |
| --- | --- | --- |
| `itinavis-ui` | `crates/itinavis-ui/` | Desktop entry point, main window, workspace layout, and integration of feature views. |
| `itinavis` | `crates/itinavis/` | Application core. Shared application state, settings, and coordination between features. |
| `itinavis-files` | `crates/itinavis-files/` | File manager backend. Shared file source interface, paths, local filesystem access, and file operations. |
| `itinavis-files-ui` | `crates/itinavis-files-ui/` | File panes, directory navigation, selection, sorting, and file operation controls. |
| `itinavis-ssh` | `crates/itinavis-ssh/` | SSH connection with SFTP file access and remote shell sessions. |
| `itinavis-ftp` | `crates/itinavis-ftp/` | FTP file source for browsing and transferring files. |
| `itinavis-s3` | `crates/itinavis-s3/` | S3-compatible file source for listing buckets and working with objects. |
| `itinavis-terminal` | `crates/itinavis-terminal/` | Terminal sessions, terminal emulation, and working-directory updates for local and remote shells. |
| `itinavis-terminal-ui` | `crates/itinavis-terminal-ui/` | Terminal view, keyboard input, and session controls. |
| `itinavis-connections` | `crates/itinavis-connections/` | Defines the common connection interface and handles actions that use both file access and a terminal. |
| `itinavis-search` | `crates/itinavis-search/` | File and folder queries, scoping, and filtering. Can reuse the index from a completed disk scan. |
| `itinavis-search-ui` | `crates/itinavis-search-ui/` | Search form, results list, and opening results in a file pane. |
| `itinavis-disk-usage` | `crates/itinavis-disk-usage/` | Directory scanning, size calculations, progress, cancellation, and reporting partial results when some paths cannot be read. |
| `itinavis-disk-usage-ui` | `crates/itinavis-disk-usage-ui/` | Scan controls, progress, errors, and disk usage visualization. |

`itinavis-ui` depends on the application core (`itinavis`) and the file pane library (`itinavis-files-ui`). Both libraries depend on `itinavis-files`. Each feature's UI library depends on its backend, and backends can be built independently of the GUI. File connectors implement the interface from `itinavis-files` so the same panes can display files from any connected source. When only GUI source files change, Cargo can reuse the compiled backend if its build inputs and enabled features stay the same. [Cargo change tracking](https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html)

The top-level `sdk/` and `plugins/` directories are reserved for possible installable extensions and sit outside the Cargo workspace.

### File and terminal connections

`itinavis-connections` depends on `itinavis-files` and `itinavis-terminal`. The two backends are independent of each other. `itinavis-ssh` implements the common connection interface from `itinavis-connections` and exposes the file and terminal capabilities the server allows. The GUI uses those capabilities to decide which actions to offer. A local connection can offer both a file pane and a terminal, while an S3 connection offers file access.

When a connection supports both, `itinavis-connections` handles actions such as opening a terminal in the file pane's current folder or showing the terminal's reported working directory in a file pane. The application uses the available actions and displays the resulting pane or terminal.

## Starting with the local file manager

To recreate the initial package layout in an empty workspace, run these commands from its root.

```sh
cargo new --bin --vcs none crates/itinavis-ui
cargo new --lib --vcs none crates/itinavis
cargo new --lib --vcs none crates/itinavis-files
cargo new --lib --vcs none crates/itinavis-files-ui
```

Add the local dependencies from the repository root.

```sh
cargo add --path crates/itinavis-files -p itinavis
cargo add --path crates/itinavis-files -p itinavis-files-ui
cargo add --path crates/itinavis -p itinavis-ui
cargo add --path crates/itinavis-files-ui -p itinavis-ui
```

Start the window in `crates/itinavis-ui/src/main.rs`. Read the contents of a local directory in `crates/itinavis-files/src/lib.rs` and display them in one pane in `crates/itinavis-files-ui/src/lib.rs`. Keep the current folder and selection in the file pane so each pane can later maintain its own state.

Run `cargo check --workspace` to check all packages and `cargo run -p itinavis-ui` to run the executable.

Use these commands when you want to scaffold the remaining packages.

```sh
cargo new --lib --vcs none crates/itinavis-ssh
cargo new --lib --vcs none crates/itinavis-ftp
cargo new --lib --vcs none crates/itinavis-s3
cargo new --lib --vcs none crates/itinavis-terminal
cargo new --lib --vcs none crates/itinavis-terminal-ui
cargo new --lib --vcs none crates/itinavis-connections
cargo new --lib --vcs none crates/itinavis-search
cargo new --lib --vcs none crates/itinavis-search-ui
cargo new --lib --vcs none crates/itinavis-disk-usage
cargo new --lib --vcs none crates/itinavis-disk-usage-ui
```
