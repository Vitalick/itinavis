English | [Русский](README.ru.md)

# Itinavis

Itinavis is a desktop file manager with local and SFTP panes, background transfers, file previews, folder size maps and an interactive SSH terminal.

To copy between folders, press **Ctrl+Shift+T** to add a pane, open the destination there, then use **Tab** to return to the source and **F5** to copy.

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

**Alt** or **F10** opens the menu. Use Left and Right to switch menus, Up and Down to choose an action, Enter to run it and Esc to return. **Help > Keyboard shortcuts** (F1) shows the current bindings. **Configuration > Toolbars** lets you add, remove and reorder buttons on the top, side and bottom bars. Reset this section to restore the original layout. Under **Launch** you can save local commands. Review the command and working folder before each run. Omit secrets because these commands are stored in plain text.

**View > Change now** (Ctrl+Shift+L) changes the workspace and the active tab's navigation. Switching to one pane hides the others and keeps their sessions open. **Tab** still reaches them. **Also use this layout at startup** saves the same choices for next time. **View > Startup** (Ctrl+Alt+L) changes the defaults for future launches without changing the open window.

In a combined SSH session, switching to **Files** hides the terminal and keeps SFTP open. Ctrl+Down brings the terminal back. If a shell is already open, switching to an SSH view reuses it.

Open **Settings** with `Ctrl+,` or the gear button. Search for a setting, choose **Current pane** or **All panes** where available and preview the result. **Apply** saves without closing, **OK** saves and closes, and **Cancel** discards changes made since the last save. The hidden file and folder bracket switches in **View** affect just the active tab. **Use pane settings** returns it to the saved settings.

On the first save after an upgrade, Itinavis backs up the old `appearance` file as `appearance.bak` and writes versioned JSON to `appearance`. Unreadable files and unknown versions are left intact.

## File panes

Click **+** above the drive buttons to open the current folder in another tab. Right-click a tab or open the arrow menu to choose a local folder, connect to SSH, duplicate, name, pin or lock a tab. Pinning prevents closing. Locking keeps the folder in place. Each tab keeps its own selection, filter, navigation history and command draft.

Drag a tab along the bar to reorder it, onto another pane to move it, or to an edge to split the pane. Drag the dotted handle next to the tabs to move a whole pane. Drop it in the center to swap panes or at an edge to dock it. Esc cancels the drag. Drag the divider to resize. In the Files workspace, Itinavis can restore the layout and local tabs on startup. It does not reconnect SSH sessions or run saved commands.

Click a drive button or use the selector for more drives. The active drive shows free and total space when available. Use **Settings > Drives** to show either control or always open the root. Otherwise, each tab remembers its last folder on each drive. Click a path segment to go up to that folder.

**File columns.** Click a heading to sort, then click again to reverse. Shift+click adds a secondary sort key, reverses it or removes it. Drag a heading to move it. Drag its right edge to resize it, or double-click the edge to fit a sample of the list. Right-click a heading or use the column button to choose fields, pin the name, switch formats and edit named sets. Local and SFTP lists have separate layouts. Permissions are octal, owner and group are numeric IDs where available. Missing values are distinct from zero.

**View > Brief list** fills columns from top to bottom within one folder. Left and Right move between columns and the wheel scrolls horizontally. The separate folder-level navigation view still shows the successive folders in your path. In very short panes the drive and path controls share a row and the headings and status bar hide until more space is available.

| Control | Action |
| --- | --- |
| Ctrl+T / Ctrl+W | Add or close a tab. Middle-click a tab to close it. |
| Ctrl+Tab / Ctrl+Shift+Tab | Switch to the next or previous tab in this pane. |
| Ctrl+Alt+T | Reopen the last closed local folder. |
| Ctrl+Shift+T / Ctrl+Shift+W | Split or close a pane. **Settings > Tabs and shortcuts** can swap these bindings with Ctrl+T and Ctrl+W. |
| Tab / Ctrl+U | Focus the next pane or swap the active pane with its neighbor. |
| Alt+F1 / Alt+F2 / Alt+D | Open the drive selector in the first, second or active pane. |
| Up / Down / Home / End | Move the cursor in the list. |
| Left / Right | In a list, Left goes to the first row like Home, or to the root if configured. In tree and column views, Left goes up one level and Right enters the selected folder. |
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
| Ctrl+R | Refresh the active folder and clear related size scans. |
| F2 / Shift+F6 | Rename one file or folder locally or over SFTP. Enter a name without a path. If the name is taken, edit it and try again. |
| F3 / Ctrl+Q | Open the configured viewer or toggle the built-in quick preview. |
| F4 | Edit a local file with an external application. |
| F5 | Review the selection and destination, then copy files or folders. |
| F6 | Confirm and move selected files or folders. |
| F7 | Create a folder. |
| F8 / Delete | Review the list and choose recycling or confirm permanent deletion. |
| Ctrl+Down | Focus the local command line or the active SSH terminal. |

**Navigation.** When you enter a folder, the cursor starts on `[..]`. Press Enter or double-click that row to go up. The cursor returns to the folder you left if it is visible. At the root, the first available item is selected. The row stays first even in an empty or filtered list. It cannot be marked or used as a file operation target. Existing marks still apply. The `\` or `/` button jumps to the root, where you can optionally show a disabled `[..]` row. F7 creates folders in the current directory, including when the list is empty.

**File names.** Toggle folder brackets in **View** or **Settings > File list**. They only affect display. Rename from **Files**, the row menu or F2. With the terminal focused, F2 goes to the shell. Windows uses the Hidden attribute and has a separate switch for System. Unix and SFTP use a leading dot. Showing and dimming hidden items are separate options. On Windows, names beginning with a dot and badges for hidden and system items have independent controls. Use **Selection** to mark or unmark by mask or invert marks.

**Name filters** match the full name of a file or folder, ignoring case. Use `*.log` for names ending in `.log` or `part-?.txt` for a single character after the dash. The filter follows the pane across folders. Hiding an item clears its mark. Each pane remembers up to 32 recent filters.

**Local commands** run in the current folder. Each local tab keeps up to 100 commands in memory and separate drafts for the last 100 folders. Up and Down recall them. Down past the newest command restores your draft. Esc returns focus to the files. Use `cd` followed by a path to change folders. Other commands run separately in `cmd.exe` on Windows or `/bin/sh` on Unix. The output area shows up to 16 KiB.

## Transfers

Press **F5** or **F6** and review the selection, total size and final path. The default destination is the nearest visible file pane. You can also choose **Tabs and bookmarks** or type an absolute directory path, even with one pane. A preview cannot receive files. For a single item you can specify a new name. After confirmation, switching tabs leaves the destination unchanged. **More options** includes masks to include or exclude (`*`, `?`, separated by `;`), preservation of supported timestamps and attributes, content verification and queuing.

**Ctrl+J** opens the queue and per-item logs. Up to two operations run at once. **Settings > Transfers and deletion** controls sequential execution, collision defaults, verification, notifications, duration and sound. A job that needs a decision frees its running slot. Return to the question from the queue. Choose skip, keep both, a different name or path, merge folders, or replace a file as appropriate. Replacing older files requires comparable timestamps. A decision for all similar cases applies only to that job. Saved defaults are limited to asking, skipping or keeping both.

Files are staged before publication. A move can rename a file on the same filesystem or copy and verify it before removing the source. Skipped files remain in place. If source removal fails, retry that step or keep both copies. On SFTP, replacement uses a temporary backup name and is not atomic. A lost connection can leave a `.itinavis-*.bak` file on the server. Retrying a failed copy starts that file from the beginning.

**F8 / Delete** lists the selected items and nested contents. Choose the local recycle bin where supported, or explicitly confirm permanent deletion. SFTP has no recycle bin. A recycle failure never switches to permanent deletion. Unsupported links stop the preflight check. Cancelling leaves completed changes in place. The queue lives in memory. Confirming exit with unfinished operations cancels them and waits for file activity to stop.

## SSH profiles and bookmarks

**Network > Server manager** (Ctrl+N) and the pinned server list share a catalog. Search by name, group, host or username, browse favorites and recent connections, or jump to an active session. Use **Quick connection** or save a named profile. Verify an unfamiliar fingerprint before saving the host key to `~/.ssh/known_hosts`. A changed host key blocks the connection.

Choose **Files** for SFTP without a shell, **Terminal** for an interactive shell without SFTP, or **Files and terminal** for both. Choose the current tab, a new tab, a neighboring pane or a split. Profiles can inherit settings or override the starting folders, file view and terminal colors. The remote starting folder sets the SFTP path. Itinavis sends no shell command when switching tabs.

Use `/` to nest groups. Change a profile's group to move it. Names can repeat across groups. Choose manual or alphabetical order. Select multiple profiles to open them in tabs or preview changes to just the checked fields. Each connection requests its own credentials. Removing a saved profile leaves active connections open.

`ssh-profiles.json` stores connection settings and key paths. Passwords, passphrases and private key contents are never saved. **Folder bookmarks** (Ctrl+D) are shared across local panes. Saved SFTP bookmarks in `bookmarks.json` follow the profile ID, host, port and user. Existing entries migrate on upgrade. Renaming or moving a profile preserves bookmarks. Changing the server or account keeps the old bookmarks separate. Quick connections keep bookmarks only for the session.

## Import settings

Open **Configuration > Import settings**. Check the proposed path or choose a `wincmd.ini` file and select **Read**. Check the encoding, select sections and compare the current and proposed settings in the two sample panes. Review unsupported entries and choose a substitute for any missing font. External sections require a separate file selection and read.

**Apply** saves a backup and updates display settings, column sets and tab records. Use **Configuration > Undo last import** to restore the previous settings in those areas. Existing tabs stay open. To open available local folders, return to the wizard and select **Open saved local tabs**. Unavailable and network paths stay as records. On Windows, batch opening also skips removable drives and paths with reparse points, including directory links. Import never runs commands, loads plugins, connects to a server or changes F2. It leaves the source file untouched.

## SSH terminal

**View > Terminal colors** (Ctrl+Shift+P) previews seven schemes. Follow the application theme or choose a separate palette. With a terminal active, **Apply** changes that session. Check **Also use for new sessions** to make it the default. From a local pane the choice applies to future sessions.

Use the tab menu to open an independent terminal on the same SSH connection. Each terminal has its own shell. Ctrl+Down from a file-only session requests a terminal. In a separate terminal tab Ctrl+Shift+F switches to the linked file tab or opens SFTP. Closing a session lists the affected tabs and transfers. Confirmed jobs can continue while the app stays open.

- **Expand terminal** (Ctrl+Shift+Enter in the terminal) and **Show both** switch views without restarting the shell.
- In the embedded terminal **Show files here** (Ctrl+Shift+F) opens the shell directory in the associated pane. It uses OSC 7 when available. Otherwise it sends a `printf` command to query `$PWD`.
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

**From a folder size to a map.** Select a folder and press Space. Enter the folder and press Ctrl+Shift+S to explore the same scan. The tab keeps recent snapshots in memory, including nested folders. Splitting a pane or duplicating a tab also reuses completed scans. You can reopen the map or go deeper without scanning those items again. Refresh with Ctrl+R after external changes, then reopen the map to recalculate.

Click **Size map** by the path or press Ctrl+Shift+S. Each folder keeps its share of the total area, with its contents drawn inside in proportion to their logical sizes. Up to 24 items appear individually at the top level. Small and filtered items count toward **Other items** in their folder. **Unaccounted** represents bytes missing from a partial breakdown. The results also populate the size column for sorting and searching.

Hover for the path, bytes and shares of the parent folder and the entire map. Click a folder frame or a nested item. Use **Zoom in**, go back or adjust **Visible levels** from 1 to 8 without rescanning. Double-click to open the item after checking its path and visibility. Use **Show in folder** to select a nested item in the file list before moving or deleting it.

If a scan is incomplete, click **Skipped** or press Ctrl+Shift+E for the skipped count and up to 32 path errors from the built-in analyzer. An external analyzer may report only the count.

The built-in size analyzer skips links, counts hard links by name and reports incomplete totals. An optional local analyzer can be selected with `ITINAVIS_SIZE_ANALYZER`. Set it to the absolute path of a trusted executable accepting `--no-gui --max-depth 0 --scan <folder>` and printing a line like `5 files, 3 folders, 1234 logical bytes, 0 scan errors`. For a single pass covering both size and map, the program must also accept `--export <file.csv>` with columns `path` (absolute canonical path), `kind` (`file` or `directory`) and `logical_bytes`, including a row for the root. The temporary report is removed after reading. Programs that only return a total can still measure a folder. Opening its map then requires a separate built-in scan. Remote scans use SFTP metadata through the built-in analyzer.

Include each file and directory with its parent and the root. Rows may be out of order. Duplicate paths, missing parents, paths outside the root and contradictory totals invalidate the report.

## Components and tests

| Crate | Responsibility |
| --- | --- |
| `itinavis-ui` | GPUI Kit window, keyboard commands, transfer panel, preferences and terminal display. |
| `itinavis` | Recursive pane layout and translations. |
| `itinavis-config` | Configuration files, atomic writes and folder bookmarks. |
| `itinavis-import` | Read-only INI parsing for supported settings, tabs and columns. |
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
