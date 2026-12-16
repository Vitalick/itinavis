English | [Русский](README.ru.md)

# Itinavis

Itinavis is a desktop file manager with local and remote file panes, S3 storage, transfers, an editor, folder analysis and terminals.

To copy between folders, press **Ctrl+Shift+T** to add a pane, open the destination there, then use **Tab** to return to the source and **F5** to copy.

## Run

Prepare [Windows](#windows), [macOS](#macos) or [Linux](#linux). From the repository root, build the debug plugins once for the current platform.

- Windows (PowerShell 7) - `./packaging/Build-Plugins.ps1`
- macOS and Linux (Terminal) - `python3 packaging/build.py plugins`

Start the application with `cargo run --locked -p itinavis-ui`.

Append `-- "path/to/folder"` to the Cargo command to choose a starting directory. After UI changes, repeat just the Cargo command. See [Local builds](#local-builds) for release builds, individual plugins and packaging.

## Profiles, portable use and installation

The [plugin guide](PLUGINS.md) covers installation, dependencies and the two SDKs. The core package includes local files and shells, search, transfers, editing and a text and hex viewer with syntax highlighting. The full package also includes network, viewer and tool modules in `plugins/`. In **Settings > Plugins**, review the loaded providers and enable or disable them for the next launch. Run `itinavis-cli plugins` to see the same information as JSON.

Run `itinavis-ui --portable` or `Portable.cmd` to keep application data in the `data` folder beside the executable. Use `itinavis-ui --workspace "D:\Itinavis\Lab"` to select a separate directory. Both options also work in [Itinavis CLI](crates/itinavis-cli/README.md). Custom workspaces keep their own SSH host trust file, settings, connections, bookmarks and viewer associations. External AWS profiles, rclone connections and SSH agents belong to the operating system.

Check the archive against a trusted SHA-256 hash, close Itinavis and extract the archive to a new folder. For a per-user installation, run the installer in that folder.

- **Windows** - double-click `Install.cmd` and tick the plugins to install. The installer uses PowerShell 7 on PATH or the built-in Windows PowerShell. If script execution is restricted, install [PowerShell 7](https://learn.microsoft.com/en-us/powershell/scripting/install/install-powershell-on-windows) or run `itinavis-ui.exe` directly from the extracted folder. Run `.\Install-Itinavis.ps1 -Uninstall` in the installation folder to remove managed files and keep user data.
- **Linux** - run `python3 install.py` to install in `~/.local/opt/itinavis`. To run directly from the archive folder, use `./itinavis-ui`.
- **macOS** - run `python3 install.py` to install in `~/Applications/Itinavis.app`, or open the extracted `Itinavis.app`. Keep the plugins inside the bundle. This preview is unsigned.

The installers verify the package manifest and include required dependencies. Already installed plugins with a different SHA-256 are selected for update. Matching plugins are left in place. On Linux and macOS, press Enter to accept the selection or enter the plugin numbers. **Help** includes the offline manuals and a diagnostic report limited to build and workspace information.

On macOS, use **⌘T** and **⌘W** for tabs, **⌘N** for a new window, **⌥⌘W** to detach a tab, **⌘1** through **⌘0** to select a tab, **⌘F** for search, **Ctrl+Q** or **⌘Y** for quick view and **⌥⌘S** for servers. **⌘↑** opens the parent folder, **⌘[** goes back and **⌘]** goes forward. Press **⌘,** for settings, **⌘M** to minimize the window and **⌘Q** to quit Itinavis. You can cancel quitting if a window has unsaved edits, live sessions or active transfers. In the terminal, **⌘C** copies a selection and **⌘V** pastes. Control sequences such as **⌃C** and Tab go to the shell.

## Connect a storage service

1. Press **Ctrl+N**, click **+** in the server list and choose **S3** as the connection type. Enter `s3://example-archive/reports/2026/` or a bucket and prefix separately. Enter the signing region, for example `eu-central-1`. Leave the endpoint empty for AWS. For another trusted service enter its HTTPS endpoint and use path-style addressing if required.
2. Choose environment credentials, a named credentials file profile, temporary manual keys with an optional session token, or public read-only access. Check the endpoint before sending signed requests. Test the connection and open it in a tab. To browse without permission to list all buckets, enter the bucket directly.
3. Use **F5** for transfers. On S3, prefixes act as directories. A move can copy, verify and then delete. This sequence can leave both objects after interruption. Provider support for conditional writes, history, tags and restore varies. Select a file and open the versions command to inspect available revisions.
4. For WebDAV enter an HTTPS collection URL. For a single HTTP resource enter the direct HTTPS link. FTP and FTPS open for reading. Use `ftps://` for explicit TLS or `ftpsi://` for implicit TLS. Plain FTP exposes passwords and contents on the network. For other storage types choose a preconfigured rclone remote. Its panel is read only and requires a separate rclone installation.

A server-side S3 copy needs permission to read source tags and complete a multipart upload. The destination condition is checked on completion, including for a small object. If a service ignores conditional DELETE, another client can change an object between the last check and removal. For shared buckets, enable versioning and check the copy before deleting the original.

## Editing and comparison

Use **Find regex** to jump to the next match. **Replace all by regex** inserts the replacement literally. An empty replacement removes matches. Undo with Ctrl+Z before saving. Toggle **Wrap lines** to change how both comparison panes display long lines.

**F4** opens the editor in the preview pane. You can also select **Edit** in F3 and switch back to preview an unsaved draft with syntax highlighting. Editing always loads the full document. The editor accepts UTF-8 and BOM-marked UTF-16 files up to 4 MiB and 50,000 lines. **Ctrl+S** requests confirmation before saving. **Save as** creates a sibling without overwriting an existing file. **Original** and **On storage** show a second pane and the first differing line. If the stored file changed, compare it and save a separate copy. Use the Files menu to create a blank document or open a local file in an external editor.

Use **Compare folders** with two open file panes. Review the proposed actions before applying them. The [CLI manual](crates/itinavis-cli/README.md) covers scheduled jobs, monitoring, synchronization plans and multi-root analysis. In **Tools**, open **SQLite query** to choose a local database, run a read-only query with Ctrl+Enter and cancel it if necessary.

## Credentials and migration

For a jump host, select an active SSH tab and open the server list. Click **+** or right-click a saved server and choose **Edit profile**. In the account settings for the next connection, check **Use this SSH connection as a jump host for this login**. Itinavis verifies each server separately. The route applies to this login only.

Use **Choose key file** in a profile or quick connection to browse for a private SSH key. You can also use a password, a key agent or server prompts. Check the endpoint and fingerprint before answering a challenge. For a saved password or manual access keys, explicitly choose the master password vault or Windows Credential Manager. The vault is bound to the profile and endpoint. Unlock it when needed, clear fields to lock, and use **Forget** before deleting a profile. Back up encrypted files with their profile. A lost master password cannot be recovered.

To migrate a previous profile tree, open **Import > Import sessions.toml** in the server list, select a copy of `sessions.toml`, review the addresses and choose profiles. Conflicting and unsupported entries are skipped. The importer leaves keys, commands and passwords behind. Imported S3 profiles require manual credentials and start read only. Undo is available until the imported catalog changes.

## Terminals, windows and analysis

Press **Ctrl+Alt+P** in a local folder, choose an installed shell, and run a command such as `Get-Location` in PowerShell. Windows options include PowerShell, CMD and WSL when installed. Unix supports local PTYs. Xterm, Xterm-256color, VT100, VT220, Linux and ANSI are terminal profiles. Compatibility depends on the remote application. Direct Telnet over TLS, Telnet, raw TCP, serial ports and local pipes or sockets are separate connection types. Choose encrypted transports for sensitive work.

The main window remembers its display, position, size and maximized or full-screen state independently of tab restoration. If that display is disconnected, the window opens on an available display. On macOS, the system menu bar shows commands for the active Itinavis window. The title bar keeps the action buttons on the right. In full screen, move the pointer to the top of the display to reveal the macOS window controls. On Windows and Linux, the menus stay in the window.

**Ctrl+Alt+N** opens a window. On startup, session restore skips empty windows when at least one window has tabs. If all windows were empty, it restores just one. **Ctrl+Alt+W** moves a tab to a new window. **Alt+1** through **Alt+0** select a tab. **Ctrl+Alt+K** locks terminal input and display. **Ctrl+Shift+M** shows the recipients in the command bar. Check each recipient before sending. **Ctrl+Shift+H** searches terminal history. Logging is optional and may capture private data. Named layouts restore connections as inactive tabs for manual review. Moving the last tab to another window closes the source window after checking for unsaved work. On Windows a placeholder follows the tab outside the window.

The command bar sits above the function keys and follows the active tab. Press **Shift+Enter** or click the return arrow to add a line to the draft. The field grows up to five lines, then scrolls. In a local folder it uses that folder as the working directory. In a connected SFTP folder, **Enter** places the command in the linked SSH terminal's draft for review. It leaves any existing terminal draft intact. In a terminal it sends the draft to the current session. Select individual sessions, a pane group, all visible sessions or all connected terminals in this window. Review the targets before confirming a broadcast. Send a line to all recipients at once or in order with a 150 ms delay between recipients. **Direct input** sends each keystroke as you type. Press **Esc** to leave that mode. Click the path or recipient name, or right-click the bar to open its menu at the pointer. The SFTP header contains the SSH, change directory and sudo actions. The bar stays in place on tabs that cannot execute commands. Double-click a splitter to equalize the two adjacent panes.

Open detailed analysis from a folder preview. A new tab beside the folder shows a live breakdown above the size map. Drag the divider to resize them. While scanning, each percentage is a share of the bytes counted so far. Use the search button on a size map to filter the snapshot by name, path, extension, size or UTC date. Selecting a result locates it on the map. **Show in folder** checks the live location before moving the file cursor.

For SFTP, Itinavis can read file metadata in one pass using GNU `find` over the existing SSH connection. No terminal tab is required. If the command is unavailable, the results are incomplete or the session is elevated, Itinavis uses up to four concurrent SFTP directory reads. Both paths count logical file sizes and skip symbolic links.

When you enter a remote folder, its path appears immediately. A spinner replaces the previous listing until the folder opens. Press **Esc** to return to the last folder, or **Retry** if the initial request was cancelled. Continuing to navigate prevents old responses from replacing the new listing.

Install `viewer-table` to filter and sort CSV, TSV and JSON Lines in formatted view. In formatted Markdown, table columns follow the alignment in the source. Wide tables scroll horizontally and repeat their header after filtering or paging. Click a row to jump to the source. Markdown plugin settings can start on the outline and show line numbers.

## Set up the workspace

Itinavis generates a subtle gradient for the entire window at startup. The pattern adapts to window size and display scale and stays in place during navigation and pane resizing. You can override the file list background. The selected tab rises and brightens. A thin violet line marks the current tab in the focused pane. By default, tabs share the available width equally. Unavailable commands on the bottom bar have muted labels. Hover to see what the command needs.

Drive tiles keep their order when you switch drives. The closed drive selector shows an icon and a short identifier such as `C` on Windows, `disk4s1` on macOS or `/sda1` on Linux. On macOS, the open list and tooltip pair the identifier with the volume name and mount path, for example `disk4s1 Untitled · /Volumes/Untitled` or `disk3s3s1 Macintosh HD · /`. If the device is unknown, it uses the last part of the mount path. Remote shortcuts show `/`. Open the list to see full names. The root folder button takes you to the top of the drive. The up arrow goes up one level. Click a parent folder in the path to open it or click the current folder to edit the path.

A new profile starts with one local folder. Windows places the address bar above a separate row of commands. On Linux, **Places** puts the path and actions on one line next to a sidebar with system folders and mounted volumes. On macOS, the path is below the listing. Choose **View > File browser style** to change the current tab. **Set default appearance** changes the default for file panes. Choose **Use default** to remove a tab override. The style and the way files are arranged are independent.

File and folder icons follow the operating system in every layout. Changing the browser style keeps the same icons. For remote files, Itinavis asks the local desktop for a file type icon using the extension. It does not download the file. If the desktop cannot supply an icon, a neutral symbol is shown.

Under **Settings > Startup**, choose the previous workspace, the launch directory, a specific folder, two folders side by side or the home screen. The home screen offers favorites, system locations, drives and a terminal launcher. You can also set the default file view. A folder passed on the command line overrides the first folder. Existing profiles keep their settings.

Window size, position, display and maximized or full-screen state are remembered independently of workspace restoration. If that display is disconnected, the window opens within the working area of an available display.

| View | How to navigate |
| --- | --- |
| Detailed list | Press Enter or double-click to open the selected item. |
| Small icons or large icons | Move between items with the arrow keys. Press Enter or double-click to open an item. |
| Gallery | Select an item in the strip to preview it above the strip. |
| Names in columns | Move down the list with Up and Down or between columns with Left and Right. |
| Folder tree | Expand branches with the arrows and click a folder to open it in the list. |
| Columns | Each level you enter stays on the left. The next column previews the selected folder. |

**File** contains commands for creating, opening and closing items. **Actions** groups F2 through F8 in the same order as the bottom bar. **Search** contains file search and list filters. Use **Window** for tabs, panes and workspaces.

On Windows and Linux, **Alt** or **F10** opens the menu. Use Left and Right to switch menus, Up and Down to choose an action, Enter to run it and Esc to return. **Help > Keyboard shortcuts** (F1) shows the current bindings. **Settings > General** previews language and theme changes immediately. **Cancel** restores the last applied choices. In **Settings > Toolbars**, show or hide the sidebar and command input, then choose a side or bottom bar to add, remove or reorder its buttons. Under **Main menu items**, pick a menu to change its order or hide individual actions. Keyboard shortcuts remain active. You can restore a single menu or reset the whole section. In **Tools > Launch** you can save local commands. Review the command and working folder before each run. Omit secrets because these commands are stored in plain text.

The magnifying glass at the top right of the window opens **Find files**. Click the gear next to **New window** to open **Settings**. Choose the interface language under **General** and the system, light or dark theme under **Appearance**. The two arrows open **Operations** (Ctrl+J). During a batch transfer, the outer ring shows overall progress and the inner ring tracks the current file. Hover for details.

The optional top toolbar takes up space only when you add buttons to it. The server list is on the left. Use **F3** for the viewer and **Ctrl+Q** for quick preview.

In a narrow window the bottom bar keeps each action on one line. Shortcut badges move into tooltips before the text shrinks. All shortcuts still work.

Under **Settings > Navigation**, choose status fields for all panes or the current pane. Counts and totals for marked items are separate from details of the item under the cursor.

**Window > Change now** (Ctrl+Shift+L) changes the workspace and the active tab's navigation. Switching to one pane hides the others and keeps their sessions open. **Tab** still reaches them. **Also use this layout at startup** saves the same choices for next time. **Window > Startup** (Ctrl+Alt+L) changes the defaults for future launches without changing the open window.

SSH terminals and SFTP files have separate tabs. Use **+** to open a compact menu by the button. The new tab opens in the same pane. **File > New tab** opens the same choices as a submenu for the last active pane. **My computer** shows usage bars when the total and free space are known. Drag it to an edge to split the pane. From SFTP, Ctrl+Down focuses the linked shell or opens one if needed.

Open **Settings** with `Ctrl+,` or the gear button. Search for a setting, choose **Current pane** or **All panes** where available and preview the result. **Apply** saves without closing, **OK** saves and closes, and **Cancel** discards changes made since the last save. The hidden file and folder bracket switches in **View** affect just the active tab. **Use pane settings** returns it to the saved settings.

On the first save after an upgrade, Itinavis backs up the old `appearance` file as `appearance.bak` and writes versioned JSON to `appearance`. Unreadable files and unknown versions are left intact.

## File panes

Press **Enter** or double-click to run a program or open a file with its default application. **F3** opens the built-in viewer. ZIP, TAR and compressed TAR archives (`.tgz`, `.tar.gz`) open in a separate read-only tab in the current pane. To use the system application for an archive, choose **Open** from the context menu. Right-click, or hold the right button if you use it for selection.

Before opening a remote file or an archive member, Itinavis shows the source and temporary destination. Cancelling skips the copy. Changes to a temporary copy are not sent back. Save any changes you want to keep elsewhere before closing Itinavis.

Press **Ctrl+B** to list files in this folder and its subfolders together. The relative folder distinguishes files with the same name. Press **Ctrl+B** again to restore the normal view.

**Alt+Enter** opens properties. Copy the path or URI, check the owner and group when available, or change the Windows read-only attribute or Unix permissions where supported. To navigate matching subfolders in two panes, open the two roots and enable **Link folder navigation**. The second pane stays in place if its folder is missing.

Click **+** or choose **File > New tab** for local files, all drives, a local shell or the server list. A live SSH session also offers SFTP and SSH on the same connection. Right-click a tab or open the arrow menu to choose a local folder, connect to SSH, duplicate, name, pin or lock a tab. Pinning prevents closing. Locking keeps the folder in place. Each tab keeps its own selection, filter, navigation history and command draft.

Drag a tab along the bar to reorder it, onto another pane to move it, or to an edge to split the pane. Adjacent tabs move aside to show where the tab will land. Release to commit the change. Over a tab bar, the tab itself previews its new position. Over the pane, shading shows where the content will open. Drag the dotted handle next to the tabs to move a whole pane. Drop it in the center to swap panes or at an edge to dock it. Esc cancels the drag. Drag the divider to resize. Automatic snapshots keep window positions, panes, tabs, active folders, cursor, scroll position, filters and list settings. Each restored local terminal starts a fresh shell in its last reported folder. Commands are never replayed. Saved remote tabs stay disconnected unless you select a startup profile.

On a restored server tab, choose **Connect** to reopen that tab using its saved profile and mode. An SFTP tab also keeps its last folder. Use **Review settings** if the profile is missing or needs changes. Other tabs stay offline.

The badge shows the source of the tab, such as **LOCAL**, **SSH** or **SFTP**. A local file pane stays green even when a folder cannot be opened. An active SSH or SFTP connection also stays green after an individual file error. Blue marks new output in a hidden terminal until you view it. Yellow means the connection is starting or needs input. Red indicates an offline tab, a failed connection or an ended session. Storage that connects on demand reports the latest folder load. Hover over the tab for details.

Use the circular arrow on a disconnected tab to reconnect. The tab keeps its title and position. A saved connection uses its profile and reopens the last regular SFTP directory when available. Reconnecting does not restore sudo access.

If Windows denies access when you open a local folder or a file in the built-in viewer or editor, you can restart Itinavis as administrator. Save any edits and wait for pending operations first. Approve the Windows prompt to restore your file tabs and retry the item. Terminals and remote sessions disconnect during the restart. Cancelling leaves the current application open. If a drive itself becomes unavailable, the panel switches to the first accessible drive.

The **Administrator** label stays in the title bar of every elevated window, including new windows and instances started as administrator. Commands and plugins also run with these rights. The rights last until you close the application. To return to standard rights, close all elevated windows and start Itinavis normally.

Click a drive button or use the selector for more drives. The active drive shows free and total space when available. Use **Settings > Drives** to show either control or always open the root. Otherwise, each tab remembers its last folder on each drive. Click a path segment to go up to that folder.

**This computer** opens all drives, user folders and available pinned locations in the current local pane. Select a label style under **Settings > Drives**. Personal names and icons in the drive overview leave the system volume label intact. To edit the address in place, click the last path segment or press Ctrl+L. Enter opens the path and Esc cancels.

**File columns.** The detailed list distributes spare space among columns that still have their default widths. The name gets the largest share. Setting a different width fixes that column in pixels. Restoring its default width lets it adjust again. Click a heading to sort, then click again to reverse. Name sorting uses the entire filename, including its extension. Equal values in other columns are ordered by ascending filename after all explicit keys. Shift+click adds a secondary sort key, reverses it or removes it. Drag a heading to move it. Drag its right edge to resize it, or double-click the edge to fit a sample of the list. Right-click a heading or use the column button to choose fields, pin the name, switch formats and edit named sets. Local and SFTP lists have separate layouts. Permissions are octal, owner and group are numeric IDs where available. Missing values are distinct from zero.

**View > Names in columns** (Ctrl+F1) fills each column from top to bottom. Columns fit their longest name and keep the detailed list's sort headings, including **Type**. Left and Right scroll across the visible edges, including when the last column is incomplete. **Detailed list** (Ctrl+F2) brings back size, date and other columns. The folder-level navigation mode is separate.

| Control | Action |
| --- | --- |
| Ctrl+T / Ctrl+W | In file panes, duplicate a local tab or choose what to open from a remote tab, and close a tab. With terminal focus, Tab, Shift+Tab and Ctrl+letter go to the shell. Use Ctrl+Shift+T or the plus button for a new tab, and middle-click to close a tab. |
| Ctrl+Tab / Ctrl+Shift+Tab | Switch to the next or previous tab in this pane. |
| Ctrl+C / Ctrl+V | In a file list, copy the marked items or the current item and paste into the open folder. On macOS use Cmd+C and Cmd+V. |
| Ctrl+Alt+T | Reopen the last closed local folder. |
| Ctrl+Shift+T / Ctrl+Shift+W | Split or close a pane. **Settings > Tabs and shortcuts** can swap these bindings with Ctrl+T and Ctrl+W. |
| Tab / Ctrl+U | Focus the next pane or swap the active pane with its neighbor. |
| Alt+F1 / Alt+F2 / Alt+D | Open the drive selector in the first, second or active pane. |
| Up / Down / Home / End | Move the cursor in the list. |
| Left / Right | In the detailed list, Left goes to the first row like Home, or to the root if configured. In tree and column views, Left goes up one level and Right enters the selected folder. |
| Enter or double-click | Open a folder, browse a supported archive or open a file in its default application. |
| Ctrl+B | Toggle the combined list of files in subfolders. |
| Backspace / Ctrl+L | Go up or enter a folder path. |
| Alt+Left / Alt+Right | Go back or forward through up to 128 visits in this pane, restoring the cursor where possible. Mouse back and forward buttons follow the pane under the pointer. Right-click either arrow to choose a visit. |
| Ctrl+D | Open the bookmarks menu. Save a folder or open the manager to search, rename, group or reorder bookmarks. Removing a bookmark keeps the folder. |
| Ctrl+F12 / Ctrl+F10 | Edit the name filter above the list. It stays visible while active. Ctrl+F10 clears it. |
| Insert / Ctrl+click / Ctrl+A | Mark items or toggle all marks. Insert advances the cursor. |
| Shift+click / Shift+arrows / Shift+Space | Select a range. Shift+Space marks from the anchor to the cursor. |
| ⌘⇧. (macOS) / Ctrl+Shift+. (Windows) | Show or hide hidden files and folders in the active file tab. The default for other tabs stays the same. |
| Space | Toggle a mark. With **Mark and calculate size**, marking a local folder with Space or the right mouse button starts a scan. Dragging starts the scans on release. Remote scans require a separate opt-in. Under **Settings > File panes > Mouse and keys**, choose what Space does and whether right-click opens a menu or marks items. Set **Right mouse button** to **Selection** and drag over rows to mark them. Start on a marked row to clear marks. Hold still until the circle fills to open the menu. In menu mode, right-click directly. Right-click empty space for the current folder's menu. On Windows, **File and folder context menu** selects the system menu or the Itinavis menu for local paths. Remote folders use the Itinavis menu. Shift+F10 opens the Itinavis menu for the current item. |
| Ctrl+Shift+S | Analyze the current or selected folder, or return to an existing size map. |
| Ctrl+Shift+E | Inspect skipped paths and errors after a partial scan. |
| Ctrl+F / Alt+F7 | Open a new file search. Enter starts it. Select a result with Up or Down, then press F3 to preview or Enter to reveal it. |
| Ctrl+G | Repeat **Search > Find in list** for the next visible match. |
| Ctrl+F3 / Ctrl+F6 | Sort by name or size. Repeat or click the column heading to reverse. Folders stay first. |
| Ctrl+R | Refresh the active folder and clear related size scans. |
| F2 / Shift+F6 | Edit a file or folder name in its row, locally or over SFTP. Press Enter to confirm or Esc to cancel. If the name is taken, correct it in place. |
| F3 / Ctrl+Q | Open the configured viewer or toggle the built-in quick preview. |
| F4 | Open a document in the built-in editor. |
| F5 | Review and copy the selection to the neighboring file pane. |
| F6 | Review and move the selection to the neighboring file pane. |
| F7 | Create a folder. |
| F8 / Delete | Review the list and choose recycling or confirm permanent deletion. |
| Ctrl+Down | Focus the local command line or switch from SFTP to the linked SSH terminal. |

**Batch rename.** Select files or folders in one directory and press **Ctrl+M**. On macOS you can also press **⌘⇧R**. The preview opens in the current pane and updates as you type. Use **Fill window** to see more columns, then **Restore size** to return to the split view. For example, enter `DSCF` in **Find** and `Trip-` in **Replace with** to turn `DSCF0295.jpg` into `Trip-0295.jpg`. Clear **Include extension** to keep replacements in the stem. The contents of the files stay unchanged.

- The name and extension masks start at `[N]` and `[E]`. Try `[YMD]_[C]_[N-4-]` for the modification date, a counter and the last four characters of the stem. Sort the preview to change the counter order.
- Use `a|b` and `x|y` to replace two strings together. In regular expressions, use `$1` for the first capture. **Replace whole name** uses just the substituted match. **F2** opens saved presets. **Name list** loads one name per line or sends the list to a text editor that waits until you close the file.
- Review conflicts and click **Rename**. The tab keeps a log and supports **Undo** until you close it. Operations require a provider that can rename without overwriting existing names. A failed operation attempts to restore the original names. If restoration fails, copy the log before closing the tab.

**File search.** Press **Ctrl+F** or **Alt+F7** in a folder to open a separate search tab. **Partial match** is on by default for search and file filters. Typing `report` matches `annual-report.txt`. Turn it off to match the entire name and supply wildcards yourself. For example, `*.txt` then matches `report.txt` and skips `report.txt.bak`. In regular expression mode, the pattern is used as entered. Try `^report[0-9]+[.]txt$`.

**File search.** Try `*.txt;*.md | build/ *.tmp` to skip build folders and temporary files. You can also use regular expressions for names. Start in the current folder, limit the search to selected items or enter paths separated by semicolons. Use `@list.txt` for one path per line. Relative paths in a list start at its parent folder. A depth of 0 searches the current level. The search follows the pane's visibility settings by default, skips links and stops at 20,000 matches.

- **With text** supports whole words, regular expressions, missing text, escape sequences and byte patterns such as `4D 5A ?? 00`. Choose UTF-8 with BOM detection, a specific UTF encoding, Windows-1251, Windows-1252, DOS 866 or KOI8-R. Regular expressions read up to 64 MiB of decoded text per file.
- **Advanced** filters by type, size in bytes through TiB, local modification date or age. **Attributes** lets you require or exclude properties such as hidden, system and read-only. For **Duplicates**, combine name, size, date and SHA-256 content checks. You can ignore file extensions.
- **Plugins** combines rules for file properties and content fields. Choose all or any, then select the field, comparison and value for each rule. You can group duplicates by a plugin field. External content providers require local files.
- **In archives** reads ZIP, JAR, EPUB, TAR and TAR.GZ, including two nested archive levels. It can search the XML parts of supported office documents. Each outer archive shares a limit of 50,000 entries and 256 MiB of expanded data across all levels. Compressed inputs are limited to 64 MiB each. Results show the internal path. Navigation and preview target the outer archive. Disable archive search to compare duplicates.
- On Windows, **Everything** lets you choose a trusted local `es.exe` and explicitly enable the running index service for this search. Only the current folder on a fixed local drive is supported. Itinavis checks candidates and applies the same filters. Index results omit unindexed files. The query times out after 15 seconds and accepts up to 100,000 paths or 32 MiB of output.
- Save named criteria in **Search templates**. Applying a preset fills the form without starting the search. It clears the index selection. The workspace stores criteria, including search text and paths, in `search-presets.json`.

**SFTP.** For a recursive search, Itinavis can use `find` over SSH and check matching files in batches with `grep` for plain UTF-8 text. It uses SFTP if the command is unavailable, the inventory is incomplete or a filter needs more metadata. Regular expressions in file contents, special encodings and uncertain matches use the normal decoder. Selected items and limited depths use the regular walk.

**Results and background tasks.** Stop a search to keep partial results. Sort or filter the results and use **Show in pane** to place a copy of the visible rows above the file list. Right-click a result to copy paths or remove the row without deleting its file. Opening a result clears the pane's name filter.

Use **Hide criteria** to make room for results. **Reset** clears all conditions. **Ctrl+Shift+S** offers a size map for the current or selected folder. From a measured folder's quick view, open the detailed report to reuse the existing scan.

Each search and size map has its own tab. Switch to another tab or press **Esc** to work while tasks run. A blank search closes on Esc. Use the tab strip to return, or reopen a task from **Search > Find files** or **Tools > Size map**. Expand a task to use the whole window. **Ctrl+W** closes the current task and removes it from the list.

**Navigation.** When you enter a folder, the cursor starts on `[..]`. Press Enter or double-click that row to go up. The cursor returns to the folder you left if it is visible. At the root, the first available item is selected. The row stays first even in an empty or filtered list. It cannot be marked or used as a file operation target. Existing marks still apply. The `\` or `/` button jumps to the root, where you can optionally show a disabled `[..]` row. F7 creates folders in the current directory, including when the list is empty.

**File names.** Toggle folder brackets in **View** or **Settings > File list**. They only affect display. Rename from **Actions**, the row menu or F2. With the terminal focused, F2 goes to the shell. Windows uses the Hidden attribute and has a separate switch for System. Unix and SFTP use a leading dot. Showing and dimming hidden items are separate options. On Windows, names beginning with a dot and badges for hidden and system items have independent controls. Use **Selection** to mark or unmark by mask or invert marks.

**Name filters** match the full name of a file or folder, ignoring case. Use `*.log` for names ending in `.log` or `part-?.txt` for a single character after the dash. The filter follows the pane across folders. Hiding an item clears its mark. Each pane remembers up to 32 recent filters.

**Local commands** run in the current folder. Each local tab keeps up to 100 commands in memory and separate drafts for the last 100 folders. Up and Down recall history in a single-line draft. In multiline drafts they move the cursor. Down past the newest command restores your draft. Esc returns focus to the files. Use `cd` followed by a path to change folders. Other commands run separately in `cmd.exe` on Windows or `/bin/sh` on Unix. The output area shows up to 16 KiB. Press Ctrl+Down to focus it. Use the clock button to copy the folder path, recall a command without running it or clear this tab’s command history.

## Transfers

Drag a file or folder to another file pane or directly onto a file tab, including a background tab in the same pane. Dragging a marked row copies the marked set. Dragging any other row copies just that item. Release over the intended destination to review it. Press **Enter** once to confirm the copy, even while the list is being prepared. **Esc** cancels the gesture or dismisses the review. A file conflict requires its own decision.

You can also drop files on a folder row in the same pane or drag them in from File Explorer. Pasting into a file list targets its open folder. When files come from several folders, confirm each source folder separately. For remote files, keep the source tab connected until you paste.

On compatible SSH servers, Itinavis asks the server to copy the data using the SFTP `copy-data` extension. File contents stay on the server during the copy. This works across separate connections regardless of their display names when the endpoint, verified host key, login, route and filesystem context match. Elevated sessions, incompatible servers and resumed transfers use the client data path. Optional content verification reads both files through the client.

In **Ctrl+J**, set a job’s priority and move waiting jobs within the same priority. The speed limit in KiB/s applies across windows to transfers that pass through the client. Enter zero for unlimited speed. Server-side copies and renames are exempt. After restarting, review interrupted local copies before resuming them.

**F5** and **F6** skip terminals and read-only destinations. When several visible folders qualify, use the arrows and Enter to choose the highlighted destination. Multiple file transfers show both overall and current file progress. Review the selection, size and final path before confirming. With one pane use **Actions > Copy to folder** or **Move to folder** and choose a tab, a bookmark or an explicit path. For a single item you can specify a new name. After confirmation, switching tabs leaves the destination unchanged. **More options** includes masks to include or exclude (`*`, `?`, separated by `;`), preservation of supported timestamps and attributes, content verification and queuing.

**Ctrl+J** opens the queue and per-item logs. Up to two operations run at once. **Settings > Transfers and deletion** controls sequential execution, collision defaults, verification, notifications, duration and sound. Choose separate alerts for connection, loss of connection, file operations, synchronization and errors. A job that needs a decision frees its running slot. Return to the question from the queue. Choose skip, keep both, a different name or path, merge folders, or replace a file as appropriate. Replacing older files requires comparable timestamps. A decision for all similar cases applies only to that job. Saved defaults are limited to asking, skipping or keeping both.

Local and SFTP files use temporary names. S3 uses conditional requests. A move can rename a file on the same filesystem or copy and verify it before removing the source. Skipped files remain in place. If source removal fails, retry that step or keep both copies. On SFTP, replacement uses a temporary backup name and is not atomic. A lost connection can leave a `.itinavis-*.bak` file on the server. Interrupted local copies can resume after checking the partial file. Other transfers restart the interrupted file.

**F8 / Delete** lists the selected items and nested contents. Choose the local recycle bin where supported, or explicitly confirm permanent deletion. SFTP has no recycle bin. A recycle failure never switches to permanent deletion. Unsupported links stop the preflight check. Cancelling leaves completed changes in place. After an interruption Ctrl+J offers eligible local copies for review. Moves and deletes are never replayed automatically. Confirming exit with unfinished operations cancels them and waits for file activity to stop.

## SSH profiles and bookmarks

The terminal tab shows the connection name, such as **develop**. File tabs include the current path, such as **develop · /srv/logs**. When space is tight, the beginning of the path is shortened to keep the current folder visible. Additional tabs of each type get separate numbers, such as **develop 02**. Right-click a tab and choose **Rename tab** to give it a personal label. Clear the field to restore automatic naming. Hover to see the connection and the full path. The terminal shows a folder only when its shell has reported a current one.

**Ctrl+N**, the left edge button and **Network > Server list** open the same list. An unpinned list hides when you move focus outside it or switch windows. Pin it to keep it beside the files. Use the same button to bring it back. Search by name, group, host or username, open a saved profile or choose **Quick connection**. Verify an unfamiliar fingerprint before saving the host key to `~/.ssh/known_hosts`. A changed host key pauses sign-in. Compare the old and new SHA-256 fingerprints. Verify the new one independently with the administrator or hosting console before confirming replacement. Cancel if you cannot verify it. Revoked keys and ambiguous records stay blocked.

Click a server to select it. Double-click its name or press **Enter** to open an SSH terminal by default. Choose **Manage > Double-click** to switch to SFTP files or both tabs. To override this for one server, right-click its name and choose **Double-click**. **Use defaults** restores the shared action. The two buttons on the right offer the remaining actions. Storage-only profiles always open files.

Right-click a server to edit its profile. Ctrl-click to toggle a server or Shift-click to select a range of servers or groups. A selected collapsed group includes its contents. Expand it to select individual servers. Delete and the trash button show the same confirmation list. Click the checkmark above the list for separate checkboxes. **Manage > Show login and address** adds a second line to each profile. Use the cross in the search field to clear the filter. The editor’s **Connect** button keeps its own connection mode, including any imported setting.

Use **+** in the server list to add a server. The editor shows just one profile. **Save** returns to the list. **Connect** uses the form without saving its changes. To add a server to a group, right-click the group. The folder button creates a group. Right-click empty space in the list to add a server, create a group or import profiles. This menu also works when the list is empty.

Drag the divider to resize the sidebar. A double-click resets its width. The filter switches between all servers, favorites, recent connections and active sessions. **By name** sorts groups and servers within their parent. **Manual** restores the saved order and enables moving servers from the context menu. New groups start collapsed. The sidebar and server picker share selections and restore the order and expanded folders from `ssh-profiles.tree.json`.

- Check groups, including empty ones, or individual servers. **Select all** includes matches in collapsed folders. **Clear selection** removes the marks.
- Press **Delete** or use the trash button above the list. It targets the checked items, or the current row if nothing is checked. Review the list before confirming. Removing a whole group includes its nested groups and servers.
- **Manage > Clear server list** removes all saved servers and groups after confirmation, including those hidden by a filter. Open sessions stay connected and stored keys are kept.
- **Import > Undo last import** appears while the imported catalog is unchanged. Review the counts before confirming. Sorting or expanding folders leaves this option available.

In **Other ways to sign in**, choose a private key file or an encrypted copy from **Itinavis keys**. Selecting a key starts a new attempt. Cancelling the file picker leaves the current prompt in place. The OpenSSH agent and Pageant on Windows use keys you have already loaded. Use **Server prompts** for a one-time code or a series of questions.

The connection tab shows the current step, prompts, cancellation and retry options. An explicit authentication method takes priority. Automatic sign-in can use the OpenSSH agent, configured or default keys, and an interactive password prompt when supported. Key passphrases and server passwords have separate prompts. By default each secret is used once. Select **Until app exit** or, on Windows, **Windows Credential Manager** before submitting to reuse it after successful sign-in. Passwords belong to the server profile and username. A passphrase applies to the same encrypted key across profiles, even if its file path changes. Replacing or re-encrypting the key requires entering the passphrase again.

Select a file under **Import** to review its scrollable folder tree. Select sessions individually, by folder or all at once. The importer accepts unencrypted session XML in UTF-8 or UTF-16 with a byte order mark (32 MiB, 4,096 entries). **Details** shows terminal settings and source fields to review. A direct username takes precedence over a unique named credential. If neither supplies a username, the field stays empty and sign-in uses the current OS username. Edit the server profile to override it. Assign an agent or an Itinavis key to the checked SSH sessions or to one session. Applying the selection adds profiles without connecting. Passwords, private keys, scripts, trusted hosts and global application settings stay in the source.

If the XML specifies an unknown sign-in method, the session stays checked. Choose a method for the checked SSH sessions, fix it in **Details** or uncheck the session before importing. **Show issues** limits bulk sign-in changes to the checked sessions with issues.

Use **Import settings** to choose fields for all servers or a subset, independently of which sessions you are importing. Open **Details** to change one entry. Clear **All terminal appearance settings** to skip fonts, styles and colors together. You can also keep your own colors while importing the font, keyboard layout and connection settings. The summary counts unsupported fields and manual exclusions separately for checked sessions, including flags set to zero.

In the SSH profile editor, choose a fixed-width font, size, weight, italic, underline or strikethrough. Set the text, background and 16 ANSI colors or copy them from another profile. **Save scheme as** saves these colors immediately. Apply, replace or delete a named copy under **My schemes**. Changing the library leaves previously applied colors intact.

You can remap individual function and navigation keys, Backspace, Delete, Tab and Escape. XML import accepts recognized keyboard layouts and simple named key pairs. Scripts, arbitrary strings and unsupported bindings stay out of the profile. **Offer recording** adds a text or raw output recording option to the SSH tab. Confirm and choose a new file to start. Imported log paths are ignored. Output can include sensitive text echoed by the server.

Set the connection timeout and keepalive interval in seconds. A zero interval disables keepalive. The missed reply limit accepts 0 to 255, with 0 for no limit. Direct connections support IPv4 or IPv6 selection and TCP_NODELAY. Delayed compression requires server support. For a group edit, mark only the fields to change and check the preview before saving.

**Port forwarding** supports local and reverse TCP rules. Choose the listening side, listening port and destination. For a local **SOCKS5** proxy, enter only the listening port. Applications on this computer can use it without a password to make TCP connections through the SSH server. Enable it only when needed. Listeners request 127.0.0.1. All imported rules start disabled. Changes take effect on the next connection.

For administrative work, select **sudo** in an SFTP tab and confirm. The server must allow the account to run the system `sftp-server` as root through sudo without a terminal. If sudo requests a password, Itinavis asks for it once and does not save it. Cancelling leaves the original tab unchanged. A successful request opens a separate red **SUDO** tab. Click **SUDO** to return to ordinary access. Itinavis does not restore sudo access on restart.

An SSH or SFTP session signed in directly as `root` has a red **ROOT** badge. To switch to an ordinary account, connect with that account. The badge reflects the SSH login and does not track user changes made inside a shell.

**Itinavis keys** in **Manage** and in the editor stores up to 64 encrypted copies of selected OpenSSH private keys (64 KiB each) in `ssh-identities.vault`. Each copy has a master password of at least eight characters. Its name and public fingerprint remain visible. Keep the original file safe. Unlocking a copy with its master password is a separate step, even when the key passphrase is saved. Select **Use key** and save the profile. Remove references from saved profiles before deleting a copy. To keep the key outside the workspace, choose the system agent. Terminal settings allow an initial grid and a scrollback limit of 0 to 10,000 lines. The grid follows the pane size after opening.

Use `/` to nest groups. Change a profile's group to move it. Names can repeat across groups. Choose manual or alphabetical order. Select multiple profiles to open them in tabs or preview changes to just the checked fields. Each connection requests its own credentials. Removing a saved profile leaves active connections open.

`ssh-profiles.json` stores connection settings and key paths. Passwords, passphrases and private key contents stay out of this file. **Folder bookmarks** (Ctrl+D) are shared across local panes. Saved SFTP bookmarks in `bookmarks.json` follow the profile ID, host, port and user. Existing entries migrate on upgrade. Renaming or moving a profile preserves bookmarks. Changing the server or account keeps the old bookmarks separate. Quick connections keep bookmarks only for the session.

## Transfer settings

In **Settings**, click **Export JSON** to save app preferences, viewer modes and plugin options. On the other computer, choose **Import JSON**, review the draft, then choose **Apply** or **OK**. **Cancel** discards the draft. Unknown plugin options are skipped and counted. Restart to apply plugin activation changes. This file may include folder paths. It excludes login credentials, keys, connection profiles, external-program associations and open tabs.

## Import settings

With the **import** plugin enabled, open **Settings > Import settings > Open INI file…**. On Windows you can enter `%APPDATA%\GHISLER\wincmd.ini` directly. Choose the file and encoding, then select **Read**. Select sections and compare the current and proposed settings in the two sample panes. Review unsupported entries and choose a substitute for any missing font. External sections require a separate file selection and read.

**Apply** saves a backup and updates display settings, column sets and tab records. Use **Settings > Undo last import** to restore the previous settings in those areas. Existing tabs stay open. To open available local folders, return to the wizard and select **Open saved local tabs**. Unavailable and network paths stay as records. On Windows, batch opening also skips removable drives and paths with reparse points, including directory links. Import never runs commands, loads plugins, connects to a server or changes F2. It leaves the source file untouched.

## SSH terminal

Open **Saved commands** on the left, below **Server list**. Open both lists to stack them vertically. Pin either list or both to keep them in view. Enter a name such as `Tools/Location` and a command such as `Get-Location`. Use `{{value}}` for a single literal parameter. **Open TOML** lists commands from a selected copy of `sessions.toml` for individual review. **Save** records the template in plain text in the workspace. Keep secrets out of it. **Insert into draft** does not send anything. Check the expanded command and recipients before sending.

The terminal menu can save the selection or screen as text. The optional HEX/ASCII viewer records the latest 8 KiB of incoming bytes after confirmation. Pausing holds a separate snapshot. Closing the viewer or locking the terminal clears the buffers.

**Ctrl+Shift+B** copies a rectangular block of terminal cells. The terminal menu can also preserve screen line breaks. For command-line work, see [interactive SFTP and the JSON Lines API](crates/itinavis-cli/README.md).

**Tools > Terminal colors** (Ctrl+Shift+P) previews the preset schemes and custom colors. Follow the application theme or choose a separate palette. With a terminal active, **Apply** changes that session. Check **Also use for new sessions** to make it the default. From a local pane the choice applies to future sessions.

Use the tab menu to open an independent terminal on the same SSH connection. Each terminal has its own shell. Switching tabs does not send shell commands. Closing a session lists the affected tabs and transfers. Confirmed jobs can continue while the app stays open.

- **Expand terminal** (Ctrl+Shift+Enter in the terminal) and **Show both** switch views without restarting the shell.
- **Show files here** (Ctrl+Shift+F) opens the shell’s folder in a linked file tab. Enable folder reporting in PowerShell options or use an OSC 7 prompt. Without a reported path, review the suggested command and send it only at an empty prompt in a compatible shell. **Show files next to the terminal** opens a file pane even when the path is unknown.
- In the file pane, use **cd here** or right-click the tab and choose **Go to this folder in the terminal**. Itinavis switches to the linked shell or opens an SSH terminal on the same SFTP connection. Review the command and send it only at an empty prompt. **Go to pane folder** in the terminal offers the same confirmation.
- Paste into the terminal with **Ctrl+Shift+V** or **Shift+Insert** on Windows and Linux, **⌘V** on macOS, or **Paste** in the context menu. **Ctrl+V** goes to the shell. A single line is pasted directly. A line break, including one at the end, opens an editable preview. **Paste** starts focused, so Enter confirms immediately. Click the text to edit it or press Esc to cancel.
- Ctrl+Shift+Up returns focus to files. While the terminal has focus it receives normal function keys.

## Viewers and analysis

The text preview detects source code by file name, path and script header. Examples include C++, Go, Python, CSS, shell startup files such as `.bashrc`, SSH keys and `.ssh/config`. Click the language button to toggle highlighting without changing the file.

Up to four SDK preview helpers can run at once. Moving the cursor cancels the previous helper. If it fails or exceeds its limits, the pane shows the built-in preview using the bytes already read. To update a plugin, close its preview, install the new executable, update the path in `viewers.conf` and retry F3. To remove it, delete the association and then its executable.

Ctrl+Q opens a preview beside the file list and follows the cursor. F3 uses this same pane when there is no matching viewer in `viewers.conf`. Esc restores the adjacent folder and selection. With one pane, the preview opens temporarily beside it. Moving through the list never launches an external program.

On a folder, Ctrl+Q shows the scan status. Choose **Calculate size** to start without marking it. The list, preview and size map reuse the same scan. Moving the cursor alone never starts a recursive scan.

The built-in viewer shows the first 16 KiB of text or hex. It highlights source code without an extra plugin. The `viewer-image` plugin detects PNG, JPEG, GIF, WebP, BMP, ICO and TIFF by file signature and shows a still frame. If the extension disagrees with the detected format, the viewer shows both beside the image dimensions. On Windows, `viewer-pdf` shows PDF files with previous and next page buttons. Use **100%** for the rendered pixels and **Fit** to see the whole image or page. For a password-protected PDF, open your PDF reader. For transparent images choose a checkerboard, white, black or a custom background. `viewer-svg` renders static UTF-8 SVG up to 4 MiB and switches between the XML and picture. You can preview an unsaved SVG in the editor. The preview renders at up to 2048 pixels on the longer side. **100%** uses the original document dimensions. External or embedded images and `<pattern>` are unsupported.

The `viewer-markdown`, `viewer-json`, `viewer-toml` and `viewer-yaml` plugins each support **Source**, **Formatted** and **Side by side** modes. Use the outline or filter, collapse a subtree, copy a path or click a row to locate its source. For larger text files, **Load source** requests up to 256 KiB. When a plugin is missing or a document is incomplete or invalid, the source stays visible. Under **Settings > Tools > Viewer**, select the extensions, names, order, local or remote scope and default view. `*` is the fallback for any text. F4 edits the original.

YAML opens as source by default. The viewer remembers the last mode separately for each file type. To return to fixed defaults, turn off mode memory in viewer settings.

`viewer-web` formats minified JS and CSS up to 4 MiB. Opening `index.js` automatically selects `index.js.map` in the same folder, even if a comment names another map. The same rule applies to CSS. The map opens as one read-only view. A unique matching filename within `sourcesContent` takes priority. Otherwise the viewer displays the embedded sources together, separated by filename. The other view buttons return to the generated file. Maps must include embedded text and fit within 8 MiB. Remote maps respect the download confirmation threshold. The viewer never fetches source URLs.

Set the automatic remote download threshold under **Settings > Tools > Viewer**. By default previews up to and including 64 MiB open automatically. Larger downloads require approval. Choose binary or decimal units, bytes or bits in the same section. Decoder limits still apply. Raster images allow up to 256 MiB of input, 16,777,216 pixels and 16,384 pixels per side. PDF page changes reuse the download.

Open **Settings > Tools > F3 associations**. Add comma-separated extensions, select an external program or a v1, v2 or v3 plugin, and enter its absolute path or a portable SDK path under `plugins/`. Reorder or disable rules as needed. **Apply** or **OK** saves the rules in `viewers.conf` with the other settings. F3 uses the first enabled match when external associations are on. Otherwise it opens the built-in viewer.

```ini
pdf,djvu=C:\Viewers\reader.wlx64
log=C:\Viewers\text.exe
```

Use only trusted programs and plugins. An ordinary external viewer receives the path as its sole argument. On Windows, Itinavis checks that a WLX plugin matches the application's processor architecture before downloading a remote file. The plugin runs in a separate process without sandboxing. External viewers read remote files from temporary copies. Keep the viewer process open while reading. When it exits, the temporary copy and any edits are discarded.

Standalone viewer examples live under `sdk/examples/outline` and `sdk/examples/table` for testing the F3 protocol. The following `viewers.conf` rule is for a manually installed Outline example.

```ini
md,markdown=itinavis-viewer-v1|plugins/itinavis-outline/itinavis-outline
```

The [viewer SDK](sdk/itinavis-viewer-sdk) accepts a temporary copy of the first 16 KiB, including for remote files. The host allows five seconds for the reply and accepts up to 64 KiB of UTF-8 output. It rejects unknown protocol versions before launching the program. The process runs with your permissions.

For structured previews use `itinavis-viewer-v2` in the same association and implement `run_blocks` in the SDK. It accepts up to 1,024 single-line headings, paragraphs, code blocks or quotes with one-based source line ranges. The size and time limits also apply to this protocol. Existing `itinavis-viewer-v1` plugins continue to return plain text.

Use the [viewer SDK](sdk/itinavis-viewer-sdk/README.md) to map extensions to a built-in language using a manifest. A plugin can also use `itinavis-viewer-v3` to select a language for the current text or mark tokens with roles such as keywords, comments or strings. The viewer applies the current theme.

**From a folder size to a map.** With the default settings, select a folder and press Space for a fast total. Itinavis keeps only the summary for this operation. With the analysis plugin installed, press Ctrl+Shift+S and choose **Analyze selected folder** or **Analyze current folder**. The first detailed scan builds the tree. A completed map can also supply totals. Use **Recalculate** to refresh a map after external changes.

The map has its own file list. The progress line shows bytes, file and folder counts and elapsed time. Each folder keeps its share of the total area, with its contents drawn inside in proportion to their logical sizes. Up to 24 items appear individually at the top level. Small items count toward **Other items** in their folder. **Unaccounted** represents bytes missing from a partial breakdown. The results also populate the pane's size column for sorting and searching.

Hover for the path, bytes and shares of the parent folder and the entire map. Select a row with Up or Down. Double-click a folder, press Enter or Right to zoom in. Left or Backspace returns to the previous area. Adjust **Visible levels** from 1 to 8 without rescanning. The file pane stays in place until you choose **Show in folder**.

If a scan is incomplete, click **Skipped** or press Ctrl+Shift+E for the skipped count and up to 32 path errors from the built-in analyzer. An external analyzer may report only the count.

The built-in analyzer skips links, counts hard links by name and reports incomplete results. A trusted local map provider can use the `size-map` adapter or the `ITINAVIS_SIZE_ANALYZER` override. The [plugin guide](PLUGINS.md) explains the CSV export. Remote folders use the built-in analyzer.

Include each file and directory with its parent and the root. Rows may be out of order. Duplicate paths, missing parents, paths outside the root and contradictory totals invalidate the report.

## Roadmap

### 0.4 — Add keys to the macOS SSH agent

Itinavis 0.3.1 can use keys already loaded in the built-in `ssh-agent` on macOS. In 0.4, we plan to let you add keys to that agent directly from Itinavis.

For example, on your first SFTP connection, you’ll enter the key’s passphrase and choose whether to add the key to the agent. While the key is loaded, other clients using the same agent, including `ssh` in Terminal and Git over SSH, can use it without asking for the passphrase again.

macOS comes first. We’ll evaluate Windows support separately.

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

The host lives in `crates/`, the SDK in `sdk/`, built-in plugins in `internal_plugins/` and separately installed plugins in `plugins/`. See the [plugin guide](PLUGINS.md) for metadata, translations, settings and dependencies.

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

[Releases](https://github.com/Vitalick/itinavis/releases) · [Star history](https://www.star-history.com/#Vitalick/itinavis&Date)

## License

Copyright © 2026 Vitalii Neumoin and Itinavis contributors.

Itinavis is licensed under the GNU General Public License v3.0 only.

This license also applies to all previous versions of Itinavis,
including v0.1.0 and v0.2.0, and the project's entire Git history,
except for third-party components governed by their own licenses.

See [LICENSE](LICENSE) for details.

## Support development

If Itinavis is useful to you, you can [support development](https://app.lava.top/4026101527) with any amount. Contributions are optional and do not purchase services.
