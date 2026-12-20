English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

| Series | Focus | Releases |
| --- | --- | --- |
| 0.4.x | Files and system integration | [0.4.4](#044---system-integration) · [0.4.5](#045---editor-and-disk-usage-improvements) |
| 0.5.x | Workspace, connections and installation | [0.5.0](#050---workspace-layout) · [0.5.1](#051---server-management) · [0.5.2](#052---terminal-controls) · [0.5.3](#053---documentation-and-screenshots) · [0.5.4](#054---application-installation) |
| 0.6.x | Distribution and updates | [0.6.0](#060---in-app-updates) · [0.6.1](#061---signed-builds-and-update-channels) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |

[Plans without a target version](#plans-without-a-target-version)

## 0.4.4 - System integration

### System context menus for local files and folders

**Windows 11.** With **System menu** enabled, the first right-click currently opens a square-cornered popup that Itinavis builds from at most five commands. **Show more options** already opens the classic Windows menu. Keep that behavior.

Replace the initial popup with the modern Windows 11 File Explorer context menu. A single right-click should show the native layout, the row of icons for common actions such as **Cut**, **Copy**, **Paste** and **Delete**, and the commands and shell extensions available for the selection.

**macOS.** Itinavis currently builds a short menu with **Open**, **Show in Finder**, **Copy** and **Copy Path**. Use the full system context menu for the selection, including **Share**, **Open With**, **Quick Actions** and **Services** where available.

**Verification.** Open the first menu for the same selection in Itinavis and in File Explorer or Finder. Try a file, a folder and multiple items. Compare the layout and available commands, then check that the actions work on the entire selection. Repeat the clipboard checks with the new menus, including copying several files at once.

## 0.4.5 - Editor and disk usage improvements

### Text editor toolbar

- Make the top toolbar more compact. Use familiar icons for common actions such as saving, undoing and searching. Keep short labels where an icon alone could be ambiguous. Show the command name and keyboard shortcut in each tooltip.
- Group related actions, use consistent icon sizes and spacing, and make active modes easy to spot. In narrow panes, keep frequent actions visible and move secondary commands into a **More** menu.

**Verification.** Narrow the pane until secondary actions move into **More**. Check that saving, undoing and searching remain accessible and that widening the pane restores the toolbar without duplicating commands.

### Disk usage analyzer

- Choose one name for the analyzer in each language and use it in menus, tabs, the plugin list, plugin settings and the user guide. For example, the Russian interface currently uses “Анализ места” in the menu and “Использование диска” in the plugin list.
- Add **Rescan selected folders** to the context menu in the analysis results. Let users select one or more folders at any depth and rescan only those folders and their contents. Refresh the size map, file and folder counts, and totals for all parent folders up to the scan root. Keep the results for other branches and the user's place in the tree.

**Verification.** Change files in two branches, rescan those folders, then compare the counts and sizes with a full scan. On APFS, include a directory reachable through two paths and check that it still counts once.

## 0.5.0 - Workspace layout

### Pane layout and dividers

- Arrange file panes and terminals in a single grid with uniform spacing and aligned dividers. Use [GPUI Kit Grid Layout](https://gpui-kit.com/component/grid-layout/) as a reference. Panes must fill the workspace. Reject drops that would leave a gap and restore the original layout on release.
- Where four panes meet, dragging a divider should move the whole line and resize all four panes by default. Allow the lower-right pane to grow leftward or upward by dragging its left or top edge.
- Briefly hold the left mouse button before dragging to highlight and move only the divider segment between two panes. Use the same hold gesture as for the context menu in right-button selection mode. When the segment comes close to the adjoining divider, snap them back into alignment to restore the four-way junction.

**Verification.** In a two-by-two layout, try both gestures on the same divider. Realign the segments, then try a drop that would leave a gap. All four panes should return to their previous positions and sizes.

## 0.5.1 - Server management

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

**Verification.** Select three servers and open them in a new window. Check that all supported sessions open together in folder order. Right-click a fourth server outside the selection and check that the next command affects only that server.

## 0.5.2 - Terminal controls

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

**Verification.** Select two of three terminals and type `hostname` in direct input mode. Only the two selected terminals should receive the keystrokes. Press `Esc`, change the selection and check that the indicators update without sending anything or adding `hostname` to the draft.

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
- In the custom flow, let users change the folder, choose plugins and add a desktop shortcut. Briefly explain what each plugin does and show which dependencies are selected automatically.
- If Itinavis is running, let users save their work, close the application and retry. Show the current step and progress during installation. Offer to launch Itinavis on completion.
- Keep MSI support for upgrades. Reuse the installation scope, folder, plugin selection and user settings so the in-app updater can upgrade an existing installation without repeating the setup steps.

**Verification.** Test quick and custom installation in both languages and themes. Install to a custom folder with a subset of plugins, then upgrade. Check the installation scope, folder, installed plugins, shortcut choice and profile after launch.

### Signing the Windows installer

The MSI is currently unsigned. Until a publicly trusted code signing certificate is available, sign the finished MSI with a self-signed Itinavis code signing certificate before calculating its SHA-256 checksum.

**Verification.** Build the MSI and open **Properties > Digital Signatures**. Check that the Itinavis signature is present and that Windows validates it on a test PC that trusts the certificate.

### Applications shortcut in the macOS DMG

Keep the Itinavis icon and the arrow pointing to the shortcut for `/Applications`. Show the standard Applications folder icon in place of the dotted square. Match Finder’s display name for the system folder, including **Applications** in English and **Программы** in Russian.

**Verification.** Open the same DMG in English and Russian, in both light and dark mode. Compare the icon and label with Finder, open the shortcut and drag Itinavis onto it. Confirm that the application lands in `/Applications`.

## 0.6.0 - In-app updates

### Checking GitHub releases and installing an update in one click

Check [GitHub Releases](https://github.com/Vitalick/itinavis/releases) in the background and notify the user when a newer version is available. One click on **Update** should start the entire process. Itinavis will detect the operating system, CPU architecture and installation type, download and verify the matching package, then launch the updater. The updater will install the new version and restart Itinavis without requiring the user to select a package, unpack files or launch an installer manually.

| Platform | Update method |
| --- | --- |
| macOS | On Apple silicon, download the ARM64 DMG and replace the installed `.app` bundle in place. |
| Linux | Replace the current AppImage with the build for the detected architecture and preserve execute permissions. |
| Windows portable | Extract the portable ZIP and update the application files in the same folder, preserving the portable profile and user data. |
| Windows MSI | Run the MSI installer automatically to upgrade the existing installation, keeping the installation folder and plugin selection. |

**Verification.** Test an upgrade from the previous release for each package type. Check the version after restart and confirm that the profile and plugin selection are intact. If package verification fails, stop before replacing files and leave the installed version usable.

## 0.6.1 - Signed builds and update channels

### Signed builds

Sign release builds and check the signature before installing an update. If the signature is missing or invalid for a package that requires one, keep the current installation and explain why the update stopped.

### Stable and preview updates

Let users choose an update channel in settings. The stable channel should offer only stable releases. The preview channel should also offer newer prereleases. Show the version and channel before the user starts an update.

**Verification.** Test with a stable release and a newer preview available at the same time. Switch channels and check which update appears. Try a package with an invalid signature and confirm that the installed application still starts.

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
- On Linux and Windows, offer to add a key to the local SSH agent after a successful sign-in with that key, if the agent is running.
- Connect through multiple SSH jump hosts and manage active tunnels. Open an SFTP command tab even when the server does not provide a shell.
- Add parameters and prompts to saved commands, and let scripts work with windows, tabs and session events.
- Open remote desktops in RDP tabs on Windows.

### Document and table previews

Extend PDF viewing to macOS and Linux and add table previews for Parquet, ORC and Avro.

### Syncing settings through Git

Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.
