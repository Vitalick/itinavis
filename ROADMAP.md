English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

## 0.4.3

### Copying between file panes

Fix copying in both directions between two file panes. Test with different writable folders, first with just two file panes, then with two or three SSH terminals side by side and a file pane below each terminal. `F5` should find destinations across columns, skip terminals and let the user choose when several folders qualify. Keep the check that prevents copying a file onto itself.

### Copying files through the system clipboard

- **macOS** - fix both `⌘C` and **Copy** in the right-click menu. After copying one or more local files in Itinavis, users should be able to paste the files into another folder in Itinavis or Finder with `⌘V` or **Paste**. Keep **Copy Path** as a separate action.
- **Windows** - both `Ctrl+C` and **Copy** worked in the reported test. Check that both still allow pasting files into another folder in Itinavis or File Explorer after the menu changes.

### System context menus

### System context menus for local files and folders

**Windows 11.** With **System menu** enabled, the first right-click currently opens a square-cornered popup that Itinavis builds from at most five commands. **Show more options** already opens the classic Windows menu. Keep that behavior.

Replace the initial popup with the modern Windows 11 File Explorer context menu. A single right-click should show the native layout, the row of icons for common actions such as **Cut**, **Copy**, **Paste** and **Delete**, and the commands and shell extensions available for the selection.

**macOS.** Itinavis currently builds a short menu with **Open**, **Show in Finder**, **Copy** and **Copy Path**. Use the full system context menu for the selection, including **Share**, **Open With**, **Quick Actions** and **Services** where available.

**Verify** the first menu shown for the same file, folder and multiple selection in Itinavis and in File Explorer or Finder. Compare the layout and available commands, then check that the actions work on the entire selection.

### Workspace grid

- Arrange file panes and terminals in a single grid with uniform spacing and aligned dividers. Use [GPUI Kit Grid Layout](https://gpui-kit.com/component/grid-layout/) as a reference. Panes must fill the workspace. Reject drops that would leave a gap and restore the original layout on release.
- Where four panes meet, dragging a divider should move the whole line and resize all four panes by default. Allow the lower-right pane to grow leftward or upward by dragging its left or top edge.
- Briefly hold the left mouse button before dragging to highlight and move only the divider segment between two panes. Use the same hold gesture as for the context menu in right-button selection mode. When the segment comes close to the adjoining divider, snap them back into alignment to restore the four-way junction.

### Command bar and recipient picker

- Keep three labeled controls visible in the bottom bar even with one terminal open. Right-clicking the bar should also open a menu with the same settings.
- **Recipients** - show a dropdown arrow and the server name for one recipient (`Recipients · build-01 ▾`) or the total for several (`Recipients · 3 terminals ▾`). Clicking the button opens the picker. Show all selected names at the top so users can check the destinations before sending.
- **Direct input** - show whether the mode is on or off. Add the tooltip “While the cursor is in this field, each keystroke goes straight to the selected terminals. You don’t need to press `Enter` to send. Press `Esc` to return to the draft.”
- **Delivery** - show the current setting on the button. For complete commands, offer **All at once** or **One at a time · 150 ms**. Explain that the delay is between terminals and does not apply to direct input.

Organize the picker into blocks matching the workspace panes. Identify each block by its position, terminal names and pane color where available. Omit internal labels such as “Group 19”. Let users toggle individual terminals or a whole block and show partial selection, for example `2 of 3`. Keep quick actions for the active terminal, visible terminals, all connected terminals and clearing the selection at the top.

### Direct terminal input

Keep the focus highlight, caret and recipient indicator visible in the command bar. In direct input mode, send keystrokes only to the selected terminals. Keep the field empty and discard the local copy of each keystroke so it cannot appear in the draft when direct input ends. Preserve normal draft editing.

Let users change the recipients while direct input is on or off. Turning it off should stop forwarding keystrokes and keep the selection for the next time.

- Show a clickable recipient indicator on each terminal tab. Distinguish tabs selected for the next broadcast from those currently receiving input.
- Clicking the indicator should add or remove that terminal without switching tabs, changing the regular tab selection or starting a broadcast. Keep the indicators and the recipient list in the command bar in sync.

### Server list context menu

Allow users to select several servers by dragging across rows in the sidebar with the right mouse button held down. Open the context menu on release.

Right-clicking a selected server should open the menu for the entire selection. Right-clicking an unselected server should select just that server. Show the number of selected servers in the menu and keep their order in the folder when opening connections.

Put the connection commands first. Each command should apply to all selected servers that support it.

| Command | Where connections open |
| --- | --- |
| Connect in tabs | One SSH terminal tab per server in the current pane. |
| Open SFTP tabs | One SFTP file tab per server in the current pane. |
| Connect in a new window | All selected sessions as tabs in one new window. |
| Connect in a new tab group | All selected sessions as tabs in one new pane alongside the current pane. |

Group the remaining actions by purpose and show only those that apply to the selection.

- **Profiles and folders** - new profile, new folder, cut, copy, delete, properties, export selected profiles and create a desktop shortcut where supported.
- **Search and tree view** - find, find next, expand or collapse all folders, refresh, sort the tree and toggle profile descriptions.

### In-app updates from GitHub

Check [GitHub Releases](https://github.com/Vitalick/itinavis/releases) in the background and notify the user when a newer version is available. One click on **Update** should start the entire process. Itinavis will detect the operating system, CPU architecture and installation type, download and verify the matching package, then launch the updater. The updater will install the new version and restart Itinavis without requiring the user to select a package, unpack files or launch an installer manually.

| Platform | Update method |
| --- | --- |
| macOS | On Apple silicon, download the ARM64 DMG and replace the installed `.app` bundle in place. |
| Linux | Replace the current AppImage with the build for the detected architecture and preserve execute permissions. |
| Windows portable | Extract the portable ZIP and update the application files in the same folder, preserving the portable profile and user data. |
| Windows MSI | Run the MSI installer automatically to upgrade the existing installation, keeping the installation folder and plugin selection. |

### README

- Add screenshots in light and dark themes showing file transfers, remote terminals and shared input across several sessions.
- Introduce Itinavis as a Commander-style dual-pane file manager (orthodox file manager, OFM) with extended support for remote terminals. Briefly explain how plugins add file viewers and access to new storage systems.
- Credit the [GPUI Kit](https://gpui-kit.com/) team and explain that the desktop interface is fully native and runs without an embedded browser engine.

## 0.5.0

### Text editor toolbar

- Make the top toolbar more compact. Use familiar icons for common actions such as saving, undoing and searching. Keep short labels where an icon alone could be ambiguous. Show the command name and keyboard shortcut in each tooltip.
- Group related actions, use consistent icon sizes and spacing, and make active modes easy to spot. In narrow panes, keep frequent actions visible and move secondary commands into a **More** menu.

### Disk usage analyzer

- Choose one name for the analyzer in each language and use it in menus, tabs, the plugin list, plugin settings and the user guide. For example, the Russian interface currently uses “Анализ места” in the menu and “Использование диска” in the plugin list.
- Fix double counting when scanning `/` on macOS. On APFS, `/Users` and `/System/Volumes/Data/Users` can lead to the same directory. Track each directory by its device ID and inode (`st_dev`, `st_ino`) across the scan. Skip a directory already visited through another path, while still scanning folders unique to the Data volume.
- Add **Rescan selected folders** to the context menu in the analysis results. Let users select one or more folders at any depth and rescan only those folders and their contents. Refresh the size map, file and folder counts, and totals for all parent folders up to the scan root. Keep the results for other branches and the user's place in the tree.
- Test both a full scan and a subtree refresh. Visiting the same directory through both paths must give the same total size and file and folder counts as visiting it once. Distinct directories with the same name must still count separately.

## Plans without a target version

### Master password for settings

Add an optional master password to protect application settings and encrypt exported files, including server profiles and plugin preferences. Importing a protected file will require the password. Existing JSON files will still open without one.

### RAW photo previews and other image formats

- Start with embedded previews for RAW photos in ARW, CR2, CR3, NEF, DNG, RAF, ORF, RW2 and PEF files. When a preview is available, the viewer will show it without processing the full RAW image.
- Add support for HEIF and HEIC photos, AVIF and JPEG XL (JXL).

### Video and animated images

Play videos and animated images automatically when you open a preview or select another file with the preview pane open.

| Media | Playback |
| --- | --- |
| Video | A seek bar shows the current position. Drag it to jump to another point in the video. |
| Animated GIF, WebP and APNG | Frames play with the timing and loop count stored in the file. Animated images have no seek bar. |

### Files, transfers and storage

- Resume interrupted SFTP transfers and multipart S3 uploads after restarting Itinavis. Verify the source and the parts already transferred before continuing.
- Recover unsaved drafts after a crash. When an external editor saves a temporary copy, offer to upload the changes after checking the remote version.
- Add FTP and FTPS uploads, WebDAV file locking and support for SCP. Extend cloud storage support with automatic renewal of temporary credentials and management of S3 buckets and object versions.
- Schedule folder synchronization in the desktop app and review conflicts before applying changes.

### Terminals and automation

- Explore opening a terminal inside a running Docker container or a container managed by another runtime.
- On Linux and Windows, offer to add a key to the local SSH agent after a successful sign-in with that key, if the agent is running.
- Connect through multiple SSH jump hosts and manage active tunnels. Open an SFTP command tab even when the server does not provide a shell.
- Add parameters and prompts to saved commands, and let scripts work with windows, tabs and session events.
- Open remote desktops in RDP tabs on Windows.

### Viewers, settings and updates

- Extend PDF viewing to macOS and Linux and add table previews for Parquet, ORC and Avro.
- Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.
- Offer signed builds and a choice between stable and preview updates.
