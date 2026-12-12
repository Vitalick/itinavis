English | [Русский](README.ru.md)

# Itinavis

Itinavis is a Rust desktop file manager with local and SFTP panes, background transfers, file viewers and an interactive SSH terminal. It opens one folder by default. Press **Ctrl+T** to add a pane, open another folder there, then use **Tab** to return to the source and **F5** to copy.

## Run

Use Rust 1.100 or later to build the desktop application. Run this command from the repository root.

```sh
cargo run --locked -p itinavis-ui
```

Append `-- "path/to/folder"` to choose a starting directory. See the [GPUI Kit build requirements](https://gpui-kit.com/docs/installation/).

## File panes

Each pane owns its folder, selection and sorting. The toolbar splits the active pane horizontally or vertically. Drag the divider to resize. The highlighted header identifies the source.

| Control | Action |
| --- | --- |
| Ctrl+T / Tab / Ctrl+W | Add a pane alongside, switch panes or close the active pane. |
| Up / Down / Home / End | Move the cursor in the list. |
| Enter or double-click | Open a folder or show a quick preview. |
| Backspace / Ctrl+L | Go up or enter a folder path. |
| Alt+Left / Alt+Right | Go back or forward in this pane's folder history. |
| Insert / Ctrl+click / Ctrl+A | Mark items or toggle all marks. Insert advances the cursor. |
| Space | Calculate a folder's logical size in the background. Press again to cancel. On a file, toggle its mark. |
| Ctrl+Shift+S | Calculate sizes for the open folder and show the size map under its file list. Esc closes the map. |
| Ctrl+F / Ctrl+G | Find an item in the current folder by part of its name and minimum bytes, or find the next match. Size searches use known sizes. |
| Ctrl+F3 / Ctrl+F6 | Sort by name or size. Repeat or click the column heading to reverse. |
| F2 / Ctrl+R | Refresh the active folder. |
| F3 / Ctrl+Q | Open the configured viewer or toggle the built-in quick preview. |
| F4 | Edit a local file with an external application. |
| F5 | Copy marked files and folders, or the current item, to the nearest visible sibling file pane. |
| F6 | Move one file to the other folder after confirmation. |
| F7 | Create a folder. |
| F8 / Delete | Permanently delete one file or empty folder after confirmation. |
| Ctrl+Down | Focus the local command line or the active SSH terminal. |

Enter a command at the bottom to run it in the current local folder. `cd` changes the pane's folder. Other commands run separately in `cmd.exe` on Windows or `/bin/sh` on Unix. The output area shows up to 16 KiB.

Language and appearance switches are in the toolbar. **Settings** (Ctrl+,) saves the startup layout, function key bar, command line, compact rows, dotfile visibility and size units. The application supports English and Russian, and light, dark and system themes.

## Transfers and SSH

**Transfers** (Ctrl+J) at the top right shows the combined byte progress of active jobs. Open it for individual paths, progress, errors and controls to pause, resume or cancel each job. An indeterminate indicator appears while planning or when the total size is unknown. A destination must be open, distinct from the source directory and visible. A preview is never a destination.

Up to two transfers run at once. Enable **Run one transfer at a time** in Settings to queue new jobs until the current ones finish. A paused running job keeps its slot and resumes from its current offset once any pending I/O completes. Paused jobs waiting to start can be skipped. The queue lasts for the current app session.

Transfers preserve existing items. Each new file is staged before publication. Cancelling leaves completed files and created folders in place. A folder containing unsupported entries such as symbolic links can stop the job. A move deletes the source file only after the copy succeeds.

**SSH** (Ctrl+N) opens a new pane beside the current one. Enter the host, port and username, then supply a password or a private key path and its optional passphrase. Verify an unfamiliar fingerprint before saving the host key to `~/.ssh/known_hosts`. A changed host key blocks the connection. Credentials are not saved.

The server must support SFTP and an interactive shell with a PTY. The session starts in the SFTP login directory. Use the same selection, preview and transfer commands locally and remotely. Transfers between two servers stream through the desktop.

- **Expand terminal** (Ctrl+Shift+Enter in the terminal) and **Show both** switch views without restarting the shell.
- **Show files here** (Ctrl+Shift+F) opens the shell directory in the associated pane. It uses OSC 7 when available. Otherwise it sends a `printf` command to query `$PWD`.
- **Go to pane folder** sends a quoted `cd` to the same shell. Use these commands at an idle POSIX shell prompt with matching SFTP paths.
- Ctrl+Shift+V pastes into the terminal. Ctrl+Shift+Up returns focus to files. While the terminal has focus it receives normal function keys.

## Viewers and analysis

Ctrl+Q follows the cursor and reads the first 16 KiB as text or hex. Esc restores the adjacent folder and selection. With one pane, the preview opens temporarily beside it. This preview never launches external code.

**Settings > Configure viewers** opens `viewers.conf` in the Itinavis configuration directory. Map comma-separated extensions to an absolute path, one association per line. The first match handles F3. Without a match, F3 uses the built-in viewer.

```ini
pdf,djvu=C:\Viewers\reader.wlx64
log=C:\Viewers\text.exe
```

Use only trusted programs and plugins. External programs receive the path as their sole argument. On Windows, the basic WLX host loads compatible DLLs of the application's bitness in a separate process without sandboxing. Remote files are downloaded to temporary copies for these viewers. Keep the viewer process open while reading. The temporary copy is removed when it exits. Changes are discarded.

The **Size map** button by the path or Ctrl+Shift+S scans the open directory. Each rectangle represents a file or subfolder in proportion to its logical bytes. Up to 24 non-empty entries appear individually. The remainder includes hidden items. Click to select an entry, double-click to open it or use the file list and Enter. Hover for the full name, size and percentage. Results also populate the size column for sorting and searching.

The built-in size analyzer skips links, counts hard links by name and reports incomplete totals. An optional local analyzer can be selected with `ITINAVIS_SIZE_ANALYZER`. Set it to the absolute path of a trusted executable accepting `--no-gui --max-depth 0 --scan <folder>` and printing a line like `5 files, 3 folders, 1234 logical bytes, 0 scan errors`. It reports a final result only. For the map it must also accept `--export <file.csv>` with columns `path` (absolute canonical path), `kind` (`file` or `directory`) and `logical_bytes`, including a row for the root. The temporary report is removed after reading. Remote scans use SFTP metadata through the built-in analyzer.

## Components and tests

| Crate | Responsibility |
| --- | --- |
| `itinavis-ui` | GPUI Kit window, keyboard commands, transfer panel, preferences and terminal display. |
| `itinavis` | Recursive pane layout and translations. |
| `itinavis-files` / `itinavis-files-ui` | File sources, copy operations and virtualized lists. |
| `itinavis-ssh` | SSH authentication, SFTP and interactive PTY channels. |
| `itinavis-viewer` / `itinavis-viewer-ui` | Stream previews, external viewers, Windows plugin host and preview pane. |
| `itinavis-analysis` | Analyzer interface, progress, cancellation and directory size calculation. |

Implement `FileSource` to add storage, `PreviewHandler` to register a stream format with `Viewer::register`, or `Analyzer` to add a scanner. Run tests with `cargo test --locked --workspace`.

[Releases](https://github.com/Vitalick/itinavis/releases) · [Star history](https://www.star-history.com/#Vitalick/itinavis&Date)

## Support development

If Itinavis is useful to you, you can [support development](https://app.lava.top/4026101527) with any amount. Contributions are optional and do not purchase services.
