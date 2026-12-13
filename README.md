English | [Русский](README.ru.md)

# Itinavis

Itinavis is a desktop file manager with local and SFTP panes, background transfers, file previews, folder size maps and an interactive SSH terminal.

To copy between folders, press **Ctrl+T** to add a pane, open the destination there, then use **Tab** to return to the source and **F5** to copy.

## Run

Use Rust 1.100 or later to build the desktop application. Run this command from the repository root.

```sh
cargo run --locked -p itinavis-ui
```

Append `-- "path/to/folder"` to choose a starting directory. See the [GPUI Kit build requirements](https://gpui-kit.com/docs/installation/).

## Set up the workspace

On first launch, choose what to open and how to browse folders. **Files** starts locally. **SSH terminal** and **SSH and files** prompt for a connection and open the terminal full size or alongside the file panes. You can start with one or two file panes in any of these views.

| View | How to navigate |
| --- | --- |
| File list | Open a folder with Enter or a double-click. |
| Folder tree | Expand branches with the arrows and click a folder to open it in the list. |
| Columns | Each level you enter stays on the left. The next column previews the selected folder. |

**View > Workspace** (Ctrl+Shift+L) changes the current workspace and the active pane's navigation. Switching to one pane hides the others and keeps their sessions open. **Tab** still reaches them. Check **Also use this layout at startup** to keep your choices. **View > Startup** (Ctrl+Alt+L) changes the defaults for future launches without changing the open window.

In an active SSH session, switching to **Files** hides the terminal and keeps SFTP open. Ctrl+Down brings the terminal back. If a session is already open, switching to an SSH view reuses it.

The toolbar switches between English and Russian and between light, dark and system themes. **Settings** (Ctrl+,) controls the function key bar, local command line, compact rows, dotfiles, size units and transfer queue.

## File panes

Each pane owns its folder, selection and sorting. The toolbar splits the active pane horizontally or vertically. Drag the divider to resize. The highlighted header identifies the source.

| Control | Action |
| --- | --- |
| Ctrl+T / Tab / Ctrl+W | Add a pane alongside, switch panes or close the active pane. |
| Up / Down / Home / End | Move the cursor in the list. |
| Left / Right | In tree and column views, go up one level or enter the selected folder. |
| Enter or double-click | Open a folder or show a quick preview. |
| Backspace / Ctrl+L | Go up or enter a folder path. |
| Alt+Left / Alt+Right | Go back or forward through up to 128 visits in this pane, restoring the cursor where possible. Failed visits leave the folder, selection and history intact. |
| Ctrl+D | Add the current folder to bookmarks, search, reorder or remove bookmarks. Press Enter to open a match. |
| Ctrl+F12 / Ctrl+F10 | Apply a name filter, reuse a recent filter or clear the current one. |
| Insert / Ctrl+click / Ctrl+A | Mark items or toggle all marks. Insert advances the cursor. |
| Space | Calculate a folder's logical size in the background, as in **View > Folder size**. Press again to cancel. On a file, toggle its mark. |
| Ctrl+Shift+S | Calculate sizes for the open folder and show the size map under its file list. Esc closes the map. |
| Ctrl+Shift+E | Inspect skipped paths and errors after a partial scan. |
| Ctrl+F / Ctrl+G | Find an item in the current folder by part of its name and minimum bytes, or find the next match. Size searches use known sizes. |
| Ctrl+F3 / Ctrl+F6 | Sort by name or size. Repeat or click the column heading to reverse. Folders stay first. |
| F2 / Ctrl+R | Refresh the active folder. |
| F3 / Ctrl+Q | Open the configured viewer or toggle the built-in quick preview. |
| F4 | Edit a local file with an external application. |
| F5 | Copy marked files and folders, or the current item, to the nearest visible sibling file pane. |
| F6 | Move one file to the other folder after confirmation. |
| Shift+F6 | Rename one file or folder in place. Enter a name without a path. Existing items are preserved. |
| F7 | Create a folder. |
| F8 / Delete | Permanently delete one file or empty folder after confirmation. |
| Ctrl+Down | Focus the local command line or the active SSH terminal. |

**Name filters** match the full name of a file or folder, ignoring case. Use `*.log` for names ending in `.log` or `part-?.txt` for a single character after the dash. The filter follows the pane across folders. Hiding an item clears its mark. Each pane remembers up to 32 recent filters.

**Local commands** run in the current folder. Each pane keeps up to 100 commands in memory. Up and Down recall them. Down past the newest command restores your draft. Esc returns focus to the files. Use `cd` followed by a path to change folders. Other commands run separately in `cmd.exe` on Windows or `/bin/sh` on Unix. The output area shows up to 16 KiB.

## Transfers

**Transfers** (Ctrl+J) at the top right shows the combined byte progress of active jobs. Open it for individual paths, progress, errors and controls to pause, resume or cancel each job. An indeterminate indicator appears while planning or when the total size is unknown. A destination must be open, distinct from the source directory and visible. A preview is never a destination.

Up to two transfers run at once. Enable **Run one transfer at a time** in Settings to queue new jobs until the current ones finish. A paused running job keeps its slot and resumes from its current offset once any pending I/O completes. Paused jobs waiting to start can be skipped. The queue lasts for the current app session.

Transfers preserve existing items. Each new file is staged before publication. Cancelling leaves completed files and created folders in place. A folder containing unsupported entries such as symbolic links can stop the job. A move deletes the source file only after the copy succeeds.

## SSH profiles and bookmarks

**SSH** (Ctrl+N) opens the connection dialog. Enter the host, port and username, then supply a password or a private key path and its optional passphrase. Choose **Connect** for a quick connection, or enter a profile name and click **Save** before connecting.

Select a saved profile to reuse, update or remove it. **New** clears the form. Switching profiles clears the password field. The file `ssh-profiles.json` stores the host, port, username, key path and optional terminal color scheme under the profile name. Passwords and passphrases are never saved. Verify an unfamiliar fingerprint before saving the host key to `~/.ssh/known_hosts`. A changed host key blocks the connection.

**Folder bookmarks** (Ctrl+D) are shared across local panes. SFTP bookmarks are saved separately for each profile name, host, port and username in `bookmarks.json`. If you change connection details, update the profile before connecting to keep bookmarks between sessions. Quick connections keep bookmarks only until disconnection.

The server must support SFTP and an interactive shell with a PTY. The session starts in the SFTP login directory. Use the same selection, preview and transfer commands locally and remotely. Transfers between two servers stream through the desktop.

## SSH terminal

**View > Terminal colors** (Ctrl+Shift+P) previews seven schemes. Follow the application theme or choose a separate palette. With a terminal active, **Apply** changes that session. Check **Also use for new sessions** to make it the default. From a local pane the choice applies to future sessions.

Use **Terminal colors** in the connection dialog to override the default for one connection. Click **Save** or **Update** to keep that scheme for the profile. **Default for new sessions** follows the current default.

- **Expand terminal** (Ctrl+Shift+Enter in the terminal) and **Show both** switch views without restarting the shell.
- **Show files here** (Ctrl+Shift+F) opens the shell directory in the associated pane. It uses OSC 7 when available. Otherwise it sends a `printf` command to query `$PWD`.
- **Go to pane folder** sends a quoted `cd` to the same shell. Use these commands at an idle POSIX shell prompt with matching SFTP paths.
- Ctrl+Shift+V pastes into the terminal. Ctrl+Shift+Up returns focus to files. While the terminal has focus it receives normal function keys.

## Viewers and analysis

Ctrl+Q follows the cursor and reads the first 16 KiB as text or hex. Esc restores the adjacent folder and selection. With one pane, the preview opens temporarily beside it. This preview never launches external code.

**Settings > Configure viewers** opens `viewers.conf` in the Itinavis configuration directory. Map comma-separated extensions to an absolute path, one association per line. F3 uses the first match or falls back to the built-in viewer.

```ini
pdf,djvu=C:\Viewers\reader.wlx64
log=C:\Viewers\text.exe
```

Use only trusted programs and plugins. An ordinary external viewer receives the path as its sole argument. On Windows, Itinavis checks that a WLX plugin matches the application's processor architecture before downloading a remote file. The plugin runs in a separate process without sandboxing. External viewers read remote files from temporary copies. Keep the viewer process open while reading. When it exits, the temporary copy and any edits are discarded.

**Itinavis preview plugins** run in a separate process and return text to the preview pane. Build the [Markdown outline example](plugins/outline) with `cargo build --locked -p itinavis-outline`. Add the following line to `viewers.conf`, replacing the path with the absolute path to the executable. Press F3 on a Markdown file to see its headings and line numbers. Comment out the line with `#` to disable the plugin. Changes apply on the next F3.

```ini
md,markdown=itinavis-viewer-v1|C:\Viewers\itinavis-outline.exe
```

The [viewer SDK](sdk/itinavis-viewer-sdk) accepts a temporary copy of the first 16 KiB, including for remote files. The host allows five seconds for the reply and accepts up to 64 KiB of UTF-8 output. It rejects unknown protocol versions before launching the program. The process runs with your permissions.

The **Size map** button by the path or Ctrl+Shift+S scans the open directory. Each rectangle represents a file or subfolder in proportion to its logical bytes. The map shows up to 24 of the largest visible items separately. Filtering updates the map and groups hidden entries under **Other items**. Click to select an entry, double-click to open it or use the file list and Enter. Hover for the full name, size and percentage. Results also populate the size column for sorting and searching.

If a scan is incomplete, click **Skipped** or press Ctrl+Shift+E for the skipped count and up to 32 path errors from the built-in analyzer. An external analyzer may report only the count.

The built-in size analyzer skips links, counts hard links by name and reports incomplete totals. An optional local analyzer can be selected with `ITINAVIS_SIZE_ANALYZER`. Set it to the absolute path of a trusted executable accepting `--no-gui --max-depth 0 --scan <folder>` and printing a line like `5 files, 3 folders, 1234 logical bytes, 0 scan errors`. It reports a final result only. For the map it must also accept `--export <file.csv>` with columns `path` (absolute canonical path), `kind` (`file` or `directory`) and `logical_bytes`, including a row for the root. The temporary report is removed after reading. Remote scans use SFTP metadata through the built-in analyzer.

## Components and tests

| Crate | Responsibility |
| --- | --- |
| `itinavis-ui` | GPUI Kit window, keyboard commands, transfer panel, preferences and terminal display. |
| `itinavis` | Recursive pane layout and translations. |
| `itinavis-config` | Configuration files, atomic writes and folder bookmarks. |
| `itinavis-files` / `itinavis-files-ui` | File sources, file operations, virtualized lists, filters and navigation. |
| `itinavis-ssh` | SSH authentication, SFTP and interactive PTY channels. |
| `itinavis-terminal` | Terminal color schemes and text styles for the visible screen. |
| `itinavis-viewer-sdk` / `itinavis-outline` | Preview plugin protocol and optional Markdown outline. |
| `itinavis-viewer` / `itinavis-viewer-ui` | Stream previews, external viewers, Windows plugin host and preview pane. |
| `itinavis-analysis` | Analyzer interface, progress, cancellation and directory size calculation. |

Implement `FileSource` to add storage, `PreviewHandler` to register a stream format with `Viewer::register`, or `Analyzer` to add a scanner. Run tests with `cargo test --locked --workspace`.

[Releases](https://github.com/Vitalick/itinavis/releases) · [Star history](https://www.star-history.com/#Vitalick/itinavis&Date)

## Support development

If Itinavis is useful to you, you can [support development](https://app.lava.top/4026101527) with any amount. Contributions are optional and do not purchase services.
