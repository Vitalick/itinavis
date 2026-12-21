English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

| Series | Focus | Releases |
| --- | --- | --- |
| 0.4.x | Input, system integration and file tools | [0.4.3](#043---file-operation-fixes) **DONE** · [0.4.4](#044---keyboard-and-scrolling-fixes) · [0.4.5](#045---system-integration) · [0.4.6](#046---confirmation-and-scrolling-settings) · [0.4.7](#047---editor-and-disk-usage-improvements) |
| 0.5.x | Workspace, connections and installation | [0.5.0](#050---workspace-layout) · [0.5.1](#051---server-management) · [0.5.2](#052---terminal-controls) · [0.5.3](#053---documentation-and-screenshots) · [0.5.4](#054---application-installation) |
| 0.6.x | Distribution and updates | [0.6.0](#060---in-app-updates) · [0.6.1](#061---update-channels) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |

[Plans without a target version](#plans-without-a-target-version)

## 0.4.3 - File operation fixes

**DONE**

Use the 0.4.3 workspace for the checks below. On macOS and Linux, follow [Components and tests](docs/BUILD.md#components-and-tests) to build the plugins and run the workspace tests. Start Itinavis with `cargo run --locked -p itinavis-ui`. Use disposable files in different writable folders.

### Copying between file panes

**DONE**

`F5` and `F6` find destinations across all columns. Skip terminals, read-only folders and destinations that would copy an item onto itself.

**Verification.**

- [x] Windows - `2826e18`. Tests copied files both ways between two panes and excluded the actual parent of a file in branch view.
- [x] Windows - `2826e18`. With a Linux OpenSSH container, `live_f5_across_sftp_columns` copied files both ways below two and three SSH terminals. The unselected column stayed unchanged.
- [x] macOS - 0.4.3 development build. GPUI tests copied both ways with `F5` between local panes and between the outer SFTP panes below two and three SSH terminals using a local OpenSSH container. The middle pane stayed unchanged. Cancelling `F6` with `Esc` left the original in place and queued no transfer.
- [x] Linux - `85c9a7b`. In Itinavis on X11 (Xvfb with software OpenGL), `F5` copied files both ways between local panes. In GPUI tests with OpenSSH in Docker, `F5` copied between the outer SFTP panes below two and three SSH terminals. With three columns, the arrow keys and `Enter` selected the intended pane. Copies matched the originals, the middle pane stayed unchanged and `Esc` cancelled `F6` without moving any files.

### Copying files through the system clipboard

**DONE**

**Verification.**

- [x] Windows - `2826e18`. The clipboard tests retained both marked paths through **Copy**, including a name with spaces and Cyrillic letters. The Windows file list passed the native path decoding test.
- [x] Windows - `2826e18`. After both `Ctrl+C` and **Copy** in the context menu, `Ctrl+V` pasted both marked files into separate folders in Itinavis and File Explorer. Names and contents matched the originals in all four folders.
- [x] macOS - 0.4.3 development build. `finder_file_urls_round_trip` preserved single and multiple file URLs with spaces, Cyrillic letters, `%` and `#` on a separate AppKit pasteboard.
- [x] macOS - 0.4.3 development build. `⌘C` and **Copy** transferred a single file and a marked pair to Finder. Pasting with `⌘V` worked in Itinavis from both apps, including a folder with a nested file. Names and contents matched, including spaces, Cyrillic letters, `%` and `#`. **Copy path** pasted just the path into the address field.
- [x] Linux - `85c9a7b`. In Itinavis on X11, `Ctrl+C` copied two marked files. After changing folders, `Ctrl+V` followed by `Esc` left the destination empty. Repeating `Ctrl+V` and pressing `Enter` copied just those two files. Both names and contents matched, including a name with spaces and Cyrillic letters.

### Dragging local files and folders

**DONE**

**Verification.**

- [x] Windows - `2826e18`. Shell tests verified same-drive moves, `Ctrl` copies, `Shift` moves, `Alt` shortcuts and cancellation. Returning to the source pane or tab did not offer to copy. A different tab, a subfolder and a drag from Explorer into the same folder did.
- [x] Windows - `2826e18`. At 100%, 150% and 200% scale, the drag image reserved room for the drop tip. In a test window limited to the image bounds, the full caption appeared below the icon for a file and a group.
- [x] Windows - `2826e18`. Before any drag from a fresh File Explorer process, a manual drag from Itinavis showed complete move, copy (`Ctrl`) and shortcut (`Alt`) captions over both the Explorer folder and the desktop.
- [x] macOS - 0.4.3 development build. `native_drag_offers_only_local_files_and_folders` offered both marked items when dragging the marked file, only the unmarked ZIP when dragging it and no native paths for remote files or ZIP contents.
- [x] macOS - 0.4.3 development build. Dragging between panes and onto an inactive tab showed the correct folder. `Esc` cancelled and `Enter` copied once. The GPUI test also confirmed the destination for an external drop.
- [x] macOS - `3962feb`. Manual checks in Finder confirmed that dragging a marked row copied the marked file and folder together. Dragging an unmarked row copied only that item. The originals stayed in place, `Esc` left no copies and dragging from ZIP or SFTP started no Finder transfer.
- [x] macOS - `3962feb`. Dragging files from Finder into Itinavis opened the copy review for the intended folder. `Esc` cancelled the transfer and a single `Enter` on the next attempt copied each file once.
- [x] Linux - `85c9a7b`. On X11, dragging two marked files to another pane and to an inactive tab showed both names and the intended folder. `Esc` left both folders empty. GPUI tests also checked side-by-side and stacked panes and confirmed that cancellation queued no transfer.

### Counting directories once on APFS and Linux

**DONE**

The local analyzer tracks directories by device and inode across a scan. Distinct directories with the same name still count separately.

**Verification.**

- [x] Linux - 0.4.3 development build. With one directory bind-mounted at two paths, the CLI and `testing/check_disk_usage.py` agreed on 6 bytes, 3 files and 8 directories. The independent walk found one duplicate and skipped nothing.
- [x] macOS - 0.4.3 development build. An independent APFS walk found 17 duplicate directories, including `/Users` and `/System/Volumes/Data/Users`. CLI totals matched the independent walk for the same stable test tree under `/private/tmp` and `/System/Volumes/Data/private/tmp`, and for a folder visible only on Data.
- [x] macOS - `3962feb`. With the same access restrictions on frequently changing directories, the CLI and the reference walk in `python3 testing/check_disk_usage.py /` agreed on 329,607,094,821 logical bytes, 3,015,273 files and 745,439 folders. Both skipped 155 entries. The reference walk found 17 aliases.

## 0.4.4 - Keyboard and scrolling fixes

### Moving by word on macOS

On macOS, `Option+←` and `Option+→` can fail to move the cursor while editing text. Make them move to the start and end of a word respectively. Preserve `Command+←` and `Command+→` for the start and end of the line and keep existing Windows and Linux shortcuts.

**Verification.** On macOS, place the cursor inside `two` in `one two three`, first in a text field and then in the command bar. From that position, `Option+←` and `Option+→` should reach the edges of `two`, and `Command+←` and `Command+→` the ends of the line.

### Terminal scroll speed on macOS, Windows and Linux

On macOS, a short gesture can scroll past several screens when reviewing the output of a completed command in an SSH terminal. Each scroll event currently moves the view by three lines regardless of the distance scrolled.

Fix excessive scrolling on macOS and check whether the issue also occurs on Windows and Linux. Investigate how to follow each platform's system settings for scroll speed and momentum. With the default Itinavis settings, users should be able to stop on a specific line and still scroll quickly through several screens.

**Verification.** On each platform, compare local and SSH terminals in Itinavis with the default terminal at the same line height. Print numbered lines using, for example, `seq 1 200` on Unix or `1..200` in PowerShell and wait for the shell prompt. Test short and long trackpad gestures and the mouse wheel in both directions. A slow trackpad gesture should allow scrolling one line at a time. Similar gestures should cover a similar distance and come to a stop at about the same time.

### Mouse wheel and trackpad input in terminal applications

Scrolling can have no effect when a full-screen application uses the alternate screen without requesting mouse events. Route vertical scrolling by terminal mode without checking the name of the running program.

| Terminal mode | Expected behavior |
| --- | --- |
| The application has requested mouse events | Forward wheel events to the application without also sending arrow keys. |
| Alternate screen without mouse reporting | Send `↑` or `↓` according to the scroll direction. Leave terminal history in place. |
| Normal screen without mouse reporting | Scroll terminal history without sending keystrokes to the shell. |

**Verification.** In a local terminal and over SSH, open a multiline file in `nano` on the alternate screen with mouse reporting off. Scroll both ways and check that the cursor moves up and down. In `htop` with mouse reporting on, check that scrolling still works without duplicate movement. Exit to the shell and verify that scrolling through previous output leaves the command line unchanged.

## 0.4.5 - System integration

### System context menus for local files and folders

**Windows 11.** With **System menu** enabled, the first right-click currently opens a square-cornered popup that Itinavis builds from at most five commands. **Show more options** already opens the classic Windows menu. Keep that behavior.

Replace the initial popup with the modern Windows 11 File Explorer context menu. A single right-click should show the native layout, the row of icons for common actions such as **Cut**, **Copy**, **Paste** and **Delete**, and the commands and shell extensions available for the selection.

**macOS.** Itinavis currently builds a short menu with **Open**, **Show in Finder**, **Copy** and **Copy Path**. Use the full system context menu for the selection, including **Share**, **Open With**, **Quick Actions** and **Services** where available.

**Verification.** On Windows 11 and macOS, compare the first menu with File Explorer or Finder for the same file, folder and multiple selection. Copy several files through the new menu and paste them into another folder. All selected files should appear there.

### Applications shortcut in the macOS DMG

Keep the Itinavis icon and the arrow pointing to the shortcut for `/Applications`. Show the standard Applications folder icon in place of the dotted square. Match Finder’s display name for the system folder, including **Applications** in English and **Программы** in Russian.

**Verification.** Open the same DMG in English and Russian, in both light and dark mode. Compare the icon and label with Finder, open the shortcut and drag Itinavis onto it. Confirm that the application lands in `/Applications`.

## 0.4.6 - Confirmation and scrolling settings

### Confirmation when closing a tab

Clicking the × on a terminal tab currently prompts for confirmation each time. In **Settings > Tabs and shortcuts**, let users turn off the prompt for closing a single tab. Keep confirmation on by default and retain the separate prompt for closing several tabs together. Pinned tabs and locked terminals must stay open.

### Confirming permanent deletion with the keyboard

After pressing `F8` or `Delete`, users currently have to tick a checkbox to confirm permanent deletion. Remove that requirement.

- Show the dialog by default and list the affected files and folders. Make the **Confirm** button and the warning that deletion cannot be undone prominent. Once the list is ready, focus **Confirm** so a single press of `Enter` confirms deletion. `Esc` cancels.
- Add an optional **Don't ask again for permanent deletion** checkbox, initially unchecked. Let users reach it with `Tab` and toggle it with `Space`. Save the choice only when they confirm.
- Add **Confirm permanent deletion** to **Settings > Transfers and deletion**. Selecting **Don't ask again** turns this setting off. Users can turn it off or back on in settings. Save the choice across restarts.
- When confirmation is off, skip the dialog for permanent deletion. Keep the current choice of deletion method and the preflight checks. If moving items to the trash fails, stop the operation.

**Verification.** On an SFTP server without trash support, select a disposable test file, press `F8`, tick the checkbox and press `Esc`. The file should remain and the next attempt should still prompt. Tick the checkbox again and confirm with `Enter`. After restarting Itinavis, press `F8` on another test file. It should be deleted without a prompt. Turn confirmation back on in settings and check that the prompt returns.

### Adjustable terminal scroll speed

If the system settings do not provide a comfortable scroll speed, add a manual adjustment for the trackpad and mouse wheel under **Settings > Terminal**. Let users increase or decrease the speed and restore the default behavior. Keep the scrollback limit unchanged.

**Verification.** On macOS, Windows and Linux, display numbered lines spanning several screens in a local terminal and an SSH terminal. Repeat the same gesture from the same line at the default, lower and higher speeds. The view should move fewer lines at the lower speed and more lines at the higher speed. Restore the default and check that the original speed returns.

## 0.4.7 - Editor and disk usage improvements

### Text editor toolbar

- Make the top toolbar more compact. Use familiar icons for common actions such as saving, undoing and searching. Keep short labels where an icon alone could be ambiguous. Show the command name and keyboard shortcut in each tooltip.
- Group related actions, use consistent icon sizes and spacing, and make active modes easy to spot. In narrow panes, keep frequent actions visible and move secondary commands into a **More** menu. Restore them without duplicates when the pane widens.

### Disk usage analyzer

- Choose one name for the analyzer in each language and use it in menus, tabs, the plugin list, plugin settings and the user guide. For example, the Russian interface currently uses “Анализ места” in the menu and “Использование диска” in the plugin list.
- Add **Rescan selected folders** to the context menu in the analysis results. Let users select one or more folders at any depth and rescan only those folders and their contents. Refresh the size map, file and folder counts, and totals for all parent folders up to the scan root. Keep the results for other branches and the user's place in the tree.

**Verification.** Change files in two branches, rescan those folders, then compare the counts and sizes with a full scan. On APFS, include a directory reachable through two paths and check that it still counts once.

## 0.5.0 - Workspace layout

### Pane layout and dividers

- Arrange file panes and terminals in a single grid with uniform spacing and aligned dividers. Use [GPUI Kit Grid Layout](https://gpui-kit.com/component/grid-layout/) as a reference. Panes must fill the workspace. Reject drops that would leave a gap and restore the original layout on release.
- Where four panes meet, dragging a divider should move the whole line and resize all four panes by default. Allow the lower-right pane to grow leftward or upward by dragging its left or top edge.
- Briefly hold the left mouse button before dragging to highlight and move only the divider segment between two panes. Use the same hold gesture as for the context menu in right-button selection mode. When the segment comes close to the adjoining divider, snap them back into alignment to restore the four-way junction.

## 0.5.1 - Server management

### Default username and SSH key for new servers

Let users set a default username and SSH key in the application settings. When they choose **Add server** in **Server list**, prefill the new SSH profile with those values. An override in one profile should apply only to that server. Changing the defaults must leave saved profiles untouched.

### Adding a key to the SSH agent after sign-in

On Linux and Windows, offer to add a key to the local SSH agent after a successful sign-in with that key if the agent is already running. This lets users reuse it for later connections. Declining should leave the current session and the agent's keys unchanged.

**Verification.** On Linux and Windows, sign in with a key while the agent is running with no keys loaded. Decline the offer and check that the agent stays empty. Accept on the next sign-in and check that the key appears. With the agent stopped, no offer should appear.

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

- **Profiles and folders** - cut, copy, export selected profiles and create a desktop shortcut where supported.
- **Search and tree view** - find, find next, expand or collapse all folders, refresh, sort the tree and toggle profile descriptions.

## 0.5.2 - Terminal controls

### Command bar and recipient picker

- Keep three labeled controls visible in the bottom bar even with one terminal open. Right-clicking the bar should also open a menu with the same settings.
- **Recipients** - add a dropdown arrow and label the button with the server name for one recipient (`Recipients · build-01 ▾`) or the number of terminals for several (`Recipients · 3 terminals ▾`). List all selected names at the top of the picker.
- **Direct input** - show the current mode in the button label. Add the tooltip “While the cursor is in this field, each keystroke goes straight to the selected terminals. You don’t need to press `Enter` to send. Press `Esc` to return to the draft.”
- **Delivery** - replace the symbols on the button with **All at once** or **One at a time · 150 ms**. Apply the delay only between deliveries of a complete command to different terminals. Explain that direct input has no delay.

Arrange recipient groups by pane position in the workspace. Replace internal labels such as “Group 19” with the pane location and show the pane color if set. For a partial selection, show the count, for example `2 of 3`.

### Changing recipients during direct input

Let users change recipients without leaving direct input mode. Keep the selection when the mode is turned off.

Remove the preview of recent keystrokes from the command bar. Keep the field empty, with the focus highlight, caret and recipient indicator visible. Do not retain typed characters or copy them into the draft on exit.

- Show a clickable recipient indicator on each terminal tab. Distinguish tabs selected for the next broadcast from those currently receiving input.
- Clicking the indicator should add or remove that terminal without switching tabs, changing the regular tab selection or starting a broadcast. Keep the indicators and the recipient list in the command bar in sync.

**Verification.** With three terminals open and sequential delivery selected, enable direct input for the first two. Use the tab indicators to replace the second recipient with the third. Type `hostname` without pressing `Enter`. Only the first and third terminals should receive the keystrokes, with no delay between them. Press `Esc` and check that the draft contains no typed characters.

### Prompts for saved command parameters

Let users add a prompt to a saved command explaining what to enter before inserting it into the draft. For example, a command that changes directories could ask for a folder path. Keep existing templates without prompts working.

## 0.5.3 - Documentation and screenshots

### README - a first look at Itinavis

Open the README with a brief explanation of what Itinavis does. Show how it combines a Commander-style dual-pane file manager (orthodox file manager, OFM) with control of multiple remote terminals in one window. Briefly explain how plugins add viewers and support for new storage systems. Credit the [GPUI Kit](https://gpui-kit.com/) team and explain that the interface is fully native and runs without an embedded browser engine.

Show what readers can do with two short examples. Give each a task heading, one readable screenshot, a short caption describing the result and a direct link to the relevant instructions. Keep setup details in the guide.

- **Copy a file to a server.** In the light theme, show a local folder and an SFTP folder side by side. Make it clear which file is selected, where it is going and where to see transfer progress.
- **Run a command on several servers.** In the dark theme, show several SSH terminals, the selected recipients and the shared command bar. Use `hostname` to show how each server's response appears in its own pane.

### User guide - how to complete a task

- Rework the long sections of the existing [user guide](docs/USER_GUIDE.md). Start with a short walkthrough for first-time users and a table of contents organized by task. Split larger topics such as file management, connections, transfers and terminals into separate files under `docs/` as needed. Link each section back to the contents.
- Start each walkthrough with the expected outcome and prerequisites. Give one action per numbered step, using the exact button and menu labels. Finish by explaining how to check the result. Put less common options and detailed settings in separate subsections.
- Place screenshots next to the steps where readers need to locate a control or recognize a change in state. For direct input, show where to open the recipient picker, how selected tabs look, how to tell active input from paused input and how to resume typing in a single terminal.
- Show the whole window when pane layout matters and a close-up when readers need to find a specific button. Caption each image to point out what to look for. Check readability at normal page width. Use sample data without real addresses or credentials.

**Verification.** Follow both README examples in English and Russian using the current build. Check the links to the relevant steps and back to the contents. Match each screenshot and caption to the controls visible in that language.

## 0.5.4 - Application installation

### Windows installation scope

The MSI currently installs Itinavis for all users. For a new installation, start the wizard without elevation and offer two options before choosing a folder.

| Option | Administrator rights | Default folder |
| --- | --- | --- |
| **Just for me** (default) | Not required | `%LOCALAPPDATA%\Programs\Itinavis` |
| **For all users** | Required | `%ProgramFiles%\Itinavis` |

Show the rights requirement next to each option. Request elevation through Windows User Account Control (UAC) only when the user selects **For all users** and clicks **Next**. On approval, restart the wizard with administrator rights on the same screen, keeping **For all users** selected. If the user cancels the prompt, leave the original wizard open so they can choose **Just for me**.

**Verification.** On a clean system, complete the default installation without a UAC prompt. Check that only the current user sees the shortcuts. Start again on a clean system, select **For all users** and click **Next**. Cancel the prompt, then retry and approve it. Check that the wizard returns to the same screen with the selection intact and that **Next** proceeds without a second prompt. After installation, launch Itinavis from another account.

### Windows installer

Give the installer a consistent Itinavis design, from the welcome screen through completion. Use the Itinavis logo, readable headings and consistent spacing. Make the primary action easy to find on each screen. Support light and dark themes and localize the installer in English and Russian.

- Offer a quick installation with recommended settings and a custom installation. Show the proposed folder and components before installation starts.
- In the custom installer, briefly describe each plugin and identify dependencies selected automatically.
- Show the current step and progress during installation.
- Let MSI upgrades reuse the installation scope, folder, plugin selection and user settings without repeating the setup wizard.

**Verification.** Test quick and custom installation in both languages and themes. Install to a custom folder with a subset of plugins, then upgrade. Check the installation scope, folder, installed plugins, shortcut choice and profile after launch.

### Signing the Windows installer

The MSI is currently unsigned. Until a publicly trusted code signing certificate is available, sign the finished MSI with a self-signed Itinavis code signing certificate before calculating its SHA-256 checksum.

**Verification.** Build the MSI and open **Properties > Digital Signatures**. Check that the Itinavis signature is present and that Windows validates it on a test PC that trusts the certificate.

## 0.6.0 - In-app updates

### Signed builds

Sign release builds and check the signature before installing an update. If the signature is missing or invalid for a package that requires one, keep the current installation and explain why the update stopped.

### Checking GitHub releases and installing an update in one click

Check [GitHub Releases](https://github.com/Vitalick/itinavis/releases) in the background and notify the user when a newer version is available. One click on **Update** should start the entire process. Itinavis will detect the operating system, CPU architecture and installation type, download and verify the matching package, then launch the updater. The updater will install the new version and restart Itinavis without requiring the user to select a package, unpack files or launch an installer manually.

| Platform | Update method |
| --- | --- |
| macOS | On Apple silicon, download the ARM64 DMG and replace the installed `.app` bundle in place. |
| Linux | Replace the current AppImage with the build for the detected architecture and preserve execute permissions. |
| Windows portable | Extract the portable ZIP and update the application files in the same folder, preserving the portable profile and user data. |
| Windows MSI | Run the MSI installer automatically to upgrade the existing installation, keeping the installation folder and plugin selection. |

**Verification.** Upgrade from the previous release for each package type. After restart, check the version, profile and plugin selection. Repeat with a missing required signature and with an invalid signature. In both cases the updater must stop before replacing files and the installed version must still start.

## 0.6.1 - Update channels

### Stable and preview updates

Let users choose an update channel in settings. The stable channel should offer only stable releases. The preview channel should also offer newer prereleases. Show the version and channel before the user starts an update.

## 0.7.0 - AI agent integration

### Built-in MCP server

Let external AI agents connect to Itinavis through the Model Context Protocol (MCP). In settings, let users enable and configure the server, review available tools and choose which ones an agent can use.

- Let agents list accessible windows, panes, tabs and active connections so they can identify the intended target before acting.
- Show which agent is requesting an action, which tool it wants to use and what the action will affect. Allow users to require confirmation for operations such as replacing files or running commands.
- Record the tool, target and outcome in an activity log. Keep credentials out of tool listings and log entries.

### Plugin tools and SDK

Extend the [plugin SDK](PLUGINS.md) so each plugin can register its own MCP tools with a name, description, parameters and result format. Make tools from enabled plugins available through the same server, subject to the same permissions as built-in tools.

For example, the disk usage analyzer could list the largest folders and the table viewer could describe columns. Document registration in the SDK and include a working example plugin.

**Verification.** Check that an agent can discover and call the example tool. Disable the plugin and check that the tool disappears and cannot be called by its previous name. Decline an operation that needs confirmation and check that the target stays unchanged and the log shows the refusal.

## 0.7.1 - MCP tools for file operations

### Finding and reading files

The initial scope covers local folders and connected remote storage. The exact tool list and parameters are still open.

- List drives, folders, file panes, their contents and the items selected by the user. Identify the pane and storage location for each selection.
- Read file contents and metadata, search by name or text and compare two folders. Include paths in results so an agent can distinguish files with the same name.

### File operations and transfers

Let agents create, copy, move and rename files and folders within the permissions granted by the user. Let them inspect the transfer queue, check progress and pause, resume or cancel a specific transfer.

**Verification.** Open a local folder and an SFTP folder side by side. Ask an agent to copy only the selected files, follow the transfer and compare the folders. Repeat with read-only access. Listing and comparison should still work, and the copy should leave the destination unchanged.

## 0.7.2 - MCP tools for terminals

### Connections and terminal tabs

The initial scope covers local terminals and remote sessions. The exact tool list and parameters are still open.

- List server folders, connection profiles and open terminals. Identify the window, pane and tab for each session without exposing saved passwords or private keys.
- Let agents open and close authorized connections and manage terminal tabs and panes. Preserve the target when the user switches to a different tab.

### Commands and results

Let agents list saved commands, run a command in one or more explicitly selected terminals and retrieve output and status for each session separately. Show the command and recipients when asking for confirmation.

**Verification.** Open three terminals. Ask an agent to run `hostname` in two of them and switch to the third tab before confirming. The agent should receive two results labeled by session. The third terminal should receive no input. Repeat and decline the request to check that no command runs.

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
- Connect through multiple SSH jump hosts and manage active tunnels. Open an SFTP command tab even when the server does not provide a shell.
- Let scripts control windows and tabs and react to session events.
- Open remote desktops in RDP tabs on Windows.

### Document and table previews

Extend PDF viewing to macOS and Linux and add table previews for Parquet, ORC and Avro.

### Syncing settings through Git

Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.
