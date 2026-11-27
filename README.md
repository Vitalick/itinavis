English | [Русский](README.ru.md)

# Itinavis

Itinavis is a Rust desktop workspace for browsing local folders and inspecting files side by side. It opens two independent file panes. Split the active pane into columns or rows, drag a divider to resize it, or close panes to work in a single view.

## Run

Run this command from the repository root.

```sh
cargo run --locked -p itinavis-ui
```

To choose a starting directory, append `-- "path/to/folder"`. The desktop uses GPUI Kit. See its [platform build requirements](https://gpui-kit.com/docs/installation/).

## File panes and preview

Select a file and press **Ctrl+Q**. The adjacent pane displays its contents and follows your selection. Press **Ctrl+Q** again or **Esc** to restore that pane's folder and selection. With a single pane, the workspace opens a temporary preview beside it.

| Control | Action |
| --- | --- |
| Up / Down | Select the previous or next entry. |
| Enter or double-click | Enter a folder or preview a file. |
| Backspace | Go to the parent folder and select the folder you left. |
| F5 | Refresh the active folder. |
| F6 | Activate the next visible file pane. |
| F7 or the copy button | Copy the selected file into the adjacent file pane's folder. Choose a different destination folder first. Existing files are preserved. |

The toolbar includes language and appearance controls. English, Russian, light, dark and system appearance are available. Preferences are saved for the next launch.

## Components

| Crate | Responsibility |
| --- | --- |
| `itinavis-ui` | GPUI Kit window, focus, pane commands and connections between components. |
| `itinavis` | Recursive layout, pane identities and interface translations. |
| `itinavis-files` | File source interface, local directory listing, streams and copying. |
| `itinavis-files-ui` | Independent file pane with virtualized rows, navigation and selection events. |
| `itinavis-viewer` | Stream preview, handler registry and built-in text and hex formats. |
| `itinavis-viewer-ui` | Preview pane, background loading and presentation. |

A selection identifies a path **and its source**. The preview pane opens a stream through `FileSource`. The Viewer reads up to 16 KiB for display plus one byte to detect truncation. A custom format crate implements `PreviewHandler` and registers its handler with `Viewer::register` when the workspace constructs the Viewer. Handlers receive the name, prefix and truncation flag in registration order. A handler may claim a file by extension or content. The fallback displays printable UTF-8 or a hex dump with offsets.

Feature crates are linked at build time. The `sdk/` and `plugins/` directories are reserved for future installable extensions. Remote file sources, integrated terminals, search and disk usage analysis are also planned.

Run the workspace tests with `cargo test --locked --workspace`.

## Planned components

The planned connection interface pairs file access with terminal sessions when the source supports both. An SSH connection could open a shell in the selected folder or send its current working directory back to a file pane. An S3 connection would provide file access.

| Package | Responsibility |
| --- | --- |
| `itinavis-ssh` | SSH connection with SFTP file access and remote shell sessions. |
| `itinavis-ftp` | FTP file source for browsing and transferring files. |
| `itinavis-s3` | S3-compatible file source for listing buckets and working with objects. |
| `itinavis-terminal` | Terminal sessions, terminal emulation, and working-directory updates for local and remote shells. |
| `itinavis-terminal-ui` | Terminal view, keyboard input, and session controls. |
| `itinavis-connections` | Defines the common connection interface and handles actions that use both file access and a terminal. |
| `itinavis-search` | File and folder queries, scoping, and filtering. Can reuse the index from a completed disk scan. |
| `itinavis-search-ui` | Search form, results list, and opening results in a file pane. |
| `itinavis-disk-usage` | Directory scanning, size calculations, progress, cancellation, and reporting partial results when some paths cannot be read. |
| `itinavis-disk-usage-ui` | Scan controls, progress, errors, and disk usage visualization. |
