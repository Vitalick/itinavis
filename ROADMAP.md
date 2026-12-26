English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.6.x | Search, navigation, plugin SDK and text appearance | [0.6.1](#061---search-and-navigation) **DONE** · [0.6.2](#062---text-appearance) |
| 0.7.x | Docker and container terminals | [0.7.0](#070---docker-in-the-file-manager) · [0.7.1](#071---container-terminals) |
| 0.8.x | AI agents and plugins | [0.8.0](#080---ai-agent-integration) · [0.8.1](#081---mcp-tools-for-file-operations) · [0.8.2](#082---mcp-tools-for-terminals) |
| 0.9.x | Network shares, storage and transfers | [0.9.0](#090---local-network-and-smb-shares) · [0.9.1](#091---remote-file-operations) · [0.9.2](#092---cloud-storage) · [0.9.3](#093---resuming-remote-transfers) · [0.9.4](#094---scheduled-folder-synchronization) |
| 0.10.x | File previews and editing | [0.10.0](#0100---photo-previews) · [0.10.1](#0101---document-and-table-previews) · [0.10.2](#0102---playback-in-the-preview-pane) · [0.10.3](#0103---saving-edits) |
| 0.11.x | Remote sessions and automation | [0.11.0](#0110---ssh-routes-and-tunnels) · [0.11.1](#0111---sftp-command-tab) · [0.11.2](#0112---session-automation) · [0.11.3](#0113---remote-desktops-on-windows) |
| 0.12.x | Settings and updates | [0.12.0](#0120---protecting-settings) · [0.12.1](#0121---workspace-settings-in-git) · [0.12.2](#0122---update-channels-after-the-website-launch) |

[Possible issues](#possible-issues)

## 0.6.1 - Search and navigation

**DONE**

### Keyboard search, replacement and navigation

**DONE**

Use **Edit** to find in the active area or replace in writable text. Search files, the text viewer and editor with `Ctrl+F`, and the terminal with `Ctrl+Shift+F`. On Mac use `⌘F` throughout. Open replacement with `Ctrl+R` or `⌘R` only in the editor. Keep file refresh and shell `Ctrl+R` input.

On Windows and Linux start cycling tabs with `Ctrl+Tab` in files or `Ctrl+Shift+Tab` in a terminal. Continue across tab types until Ctrl is released. On Mac support `⌘Tab` when the system delivers the shortcut to the window. Switch panes with `Tab` in files and `Shift+Tab` in a terminal. Use `Ctrl+Shift+H` or `⇧⌘F` for **Show files here**.

- [x] Windows - 0.6.1. Verified Edit menu and keyboard search, editor-only replacement, PowerShell and Docker OpenSSH history, pane focus, mouse selection and Ctrl held across file and terminal tabs. Simulated Linux and Mac shortcuts also reached the correct controls.
- [x] macOS 26.3.1 (arm64) - 0.6.1. Native **Edit > Find** and `⌘F` opened search in files, text preview, editor and zsh. `⌘R` refreshed the folder and opened replacement in the editor. Both `⌘Tab` delivered directly to the window and `Ctrl+Tab` switched between file and zsh tabs in the same pane.

### Choose permanent deletion before confirming

**DONE**

For local items with trash support, leave **Delete permanently** unchecked on `Delete` or `F8`. Start with it checked on `Shift+Delete` (Windows and Linux) or `⌥⌘⌫` (Mac). Allow changing the choice in either direction and never remember it for the next operation.

- [x] Windows - 0.6.1. Checked the default and alternate choices, cancellation, group deletion, the Mac key event and both languages of the confirmation dialog.
- [x] macOS 26.3.1 (arm64) - 0.6.1. In AppKit, `⌥⌘⌫` opened one dialog with **Delete permanently** checked. After `Esc`, `F8` opened one with the box unchecked. Cancelling both left the file intact.

### A shared search bar for the terminal and text editor

**DONE**

Open a compact bar above the active tab’s content so users can refine a query while reading the results.

- Place four controls at the end of the search field in the following order — **Insert newline**, **Match case**, **Whole words** and **Regular expression**. Support multiline queries in both plain text and regex modes. Give the icons tooltips and accessible names.
- Show the result count, previous and next arrows and a **Filter search results** menu beside the field. Highlight matches, distinguish the current one and scroll it into view. Distinguish an invalid expression from zero matches.
- Allow users to search within the current selection. Keep the original search range as users move between matches.
- Show active search options and editor toolbar modes as pressed buttons. Center the icons without reserving space for checkmarks.

- [x] Windows - 0.6.1. Checked multiline input, navigation and invalid patterns. The bar fits narrow windows in both interface languages.
- [x] macOS 26.3.1 (arm64) - 0.6.1. Checked English and Russian editor and terminal layouts at window widths of 740 and 1400 points. Icon buttons have equal sizes and the active options stay highlighted.

### Search terminal output

**DONE**

The terminal has no visible search field. **Find in terminal history** opens a dialog that closes after the first search. To find an earlier error, users need a way to refine the query and move between matches while reading the output.

- Add a visible search button. Open the same bar from the existing context menu command and keyboard shortcut. Preserve the shortcuts for moving between matches.
- Search the visible screen and the lines still available in scrollback in the active terminal tab, including local and SSH sessions. The filter switches between all output and the selection. Never show replacement controls in the terminal.
- Keep the search text and navigation keys out of the shell. Closing search returns focus to the terminal and preserves the current input.

**Verification.** Print the same message twice in one tab and scroll the first occurrence off screen. Open a second tab with the same message. Search in the first tab and check that navigation reaches both occurrences there and stays in that tab.

- [x] Windows - 0.6.1. Both messages were found in the first tab only. Checked scrollback navigation and focus return in PowerShell and an SSH session with local OpenSSH.

### Find and replace in the text editor

**DONE**

The editor currently separates plain text search from regular expressions. **Replace all by regex** treats replacement text literally, so users cannot reuse parts of a match.

- Open the shared bar from the editor’s search commands. In addition to **Search in selection**, offer the following scopes for recognized languages — **Anywhere**, **In comments**, **In string literals**, **Except comments**, **Except string literals** and **Except comments and string literals**.
- In an editable document, use the disclosure arrow to expand a second row. Place **Insert newline** and **Preserve case** at the end of the replacement field. Let users replace the current match, replace all matches in scope or exclude individual matches.
- In regex mode, allow references to captured groups in the replacement. For example, replacing `(\w+), (\w+)` with `$2 $1` turns `Smith, Ana` into `Ana Smith`. In plain text mode, keep `$1` literal. Preserve empty replacements and undo.
- Preview the replacement next to the current match and show the number of changes on **Replace all**. Account for capture groups, case, exclusions and unchanged text.

**Verification.** Select code containing the same text in a comment, a string literal and a variable name. Exclude comments and string literals, replace all and undo. Only the variable name inside the selection should change, and undo should restore the original text.

- [x] Windows - 0.6.1. Only the selected variable changed and undo restored the original text. Also checked capture substitutions and skipping a match.
- [x] macOS 26.3.1 (arm64) - 0.6.1. The preview showed `Ana Smith` for `Smith, Ana`. Verified the change count during navigation, exclusion, case preservation, empty replacement and a single edit. Replacing within a filtered selection and undoing it preserved the rest of the text.

### Register sidebar sections through the plugin SDK

**DONE**

The app currently creates the **Server list** and **Saved commands** buttons itself. The SDK's `menu` field identifies supported actions but cannot add a section to the left sidebar.

- Let a native plugin register a button and its panel alongside the two built-in lists. The plugin supplies a stable ID, localized title, icon, list or tree and actions for its items. The app renders the section and handles keyboard navigation, pinning and visibility.
- Let users open, pin and hide each section independently. Respect the existing sidebar visibility setting and keep the order and shortcuts of the two built-in lists.
- Keep **Import** in the server list and **Import settings** in the application menus. The bundled import plugin adds no sidebar button.

**Verification.** Pin **Server list** and a plugin section. Disable the plugin and restart Itinavis. Its button and panel should disappear while **Server list** stays pinned. Re-enable the plugin and restart. Its button should appear exactly once.

- [x] Windows - 0.6.1. Across three launches with one profile, the server list stayed pinned. The sample section disappeared when disabled and returned with one button when enabled.
- [x] macOS 26.3.1 (arm64) - 0.6.1. With the bundled plugins, only the two built-in lists appeared. **Server list > Import** offered XML and **Itinavis > Import settings** opened the import options. The restart test passed with a test-only section.

## 0.6.2 - Text appearance

### Configure the text editor’s appearance in Settings

The terminal lets users preview fonts and colors together. The text editor lacks an equivalent page in the application settings.

- Add **Settings > Text editor** with the same layout as the terminal settings. Group font family, size, weight, style and spacing together. Show colors for text, background, selection and syntax highlighting alongside a live code sample.
- Let users preview changes without modifying the open file, restore defaults, apply changes or cancel. Remember the editor’s appearance across restarts independently of the viewer and terminal.

### Enable font ligatures

Add a **Ligatures** switch beside the font controls in the text editor, text file viewer and, where the character grid permits it, terminal profiles. Let users choose independently for each. Show examples such as `->`, `!=` and `===` in the selected font. Keep individual characters visible when the font lacks the corresponding ligature.

**Verification.** Use a font that combines the sample characters. Toggle ligatures, move the cursor through each character and copy part of a sequence. Search and copy must use the original characters. In the terminal, the following text must stay in the same columns.

## 0.7.0 - Docker in the file manager

### Check and extend the plugin SDK

Before implementing the Docker plugin, check whether the [plugin SDK](PLUGINS.md) lets a native plugin open a virtual folder from the selected pane, list, preview and modify files, reuse the SSH connection behind an SSH or SFTP tab and open an interactive terminal. Keep passwords and private keys out of the plugin.

Reuse the filesystem and SSH APIs. Add only the missing operations to the SDK in this release. If an incompatible change is necessary, document which plugins it affects and how to migrate them.

### Choose a host and connection in the sidebar

Add a native plugin with a virtual **Docker** folder. If the plugin provides both filesystem and terminal features, a possible library name is `multi-docker`. One proposed entry point is a **Docker** button next to **Server list** and **Saved commands** in the left sidebar.

1. When the section opens, select the host associated with the active tab. Show the computer name for a local tab or the server name for SSH or SFTP.
2. Let users switch between the local computer and open connections in the **Docker** section. Show a tree with **Containers**, **Volumes** and **Images** under the selected host.
3. Open the selected item in a file pane labeled with the host and item name. Keep the pane tied to its original host when the user switches tabs or selects another server in the sidebar.

- On Windows, macOS and Linux, keep local Docker available even when the SSH plugin is disabled.
- From an SSH terminal or SFTP tab, reuse the existing SSH connection without another sign-in. Check whether the current user can access Docker on the server over SSH.
- If the server allows only SFTP, the user lacks permission or Docker is unavailable, explain why and keep the original session usable. Never redirect operations to local Docker if the connection drops.

### Browse containers, volumes and images

Open each item as a folder with the usual file pane controls for navigating directories, moving up a level and previewing files.

| Section | What opens in the file pane |
| --- | --- |
| Containers | Show each container's name and state. Open the filesystem of a running or stopped container without changing its state. |
| Volumes | Open a volume directly by name without selecting a container, even if no container mounts it. |
| Images | Open an image by tag or ID for read-only access, even if no container uses it. Do not run its startup command. |

**Verification.** Create two volumes with the same name and different files, one locally and one on the server. Detach both volumes. Open the local volume, then the remote one from SSH and SFTP tabs. Each pane should keep showing the file for its host. On an SFTP-only server, check that SFTP file access still works after Docker access fails.

### File operations in volumes and containers

- Copy files and folders in both directions between a volume or container and another pane, including local and SFTP panes. Support copying between a volume and a container.
- Create files and folders, edit and save files, and move, rename or delete selected items. Respect user permissions, mount options and the operations Docker supports in the container's current state.
- For read-only access or an unsupported operation, explain the restriction and keep browsing available. When moving a file between panes, remove the source only after the copy succeeds.

**Verification.** Copy a local file into a remote volume, then from the volume into a running container. Edit the file in the container, copy it to the adjacent SFTP pane and compare the contents. Attempt to move a file into a read-only directory and check that the source remains intact. Browse a stopped container and an unused image without starting either.

## 0.7.1 - Container terminals

### Terminal inside a running container

From **Containers** or the file pane, open an interactive terminal inside the selected container in a separate tab. Use the same local Docker instance or SSH connection as the file pane. Include the host and container names in the tab title.

Offer a terminal only for a running container with an available shell. For a stopped container or one without a shell, explain the limitation and keep supported file operations available. Omit the terminal action for volumes and images.

**Verification.** Open local and remote containers with the same name and different contents in a test file. From an SFTP tab, select the remote container in **Docker** and open a terminal. Switch to a local pane, return to the terminal and read the file. It should show the remote container's contents.

### Other container runtimes

Explore which other container runtimes can open an interactive terminal in a selected running container. Check whether the Docker workflow for selecting a host and container can be reused locally and over SSH.

## 0.8.0 - AI agent integration

### Built-in MCP server

Let external AI agents connect to Itinavis through the Model Context Protocol (MCP). In settings, let users enable and configure the server, review available tools and choose which ones an agent can use.

- Let agents list accessible windows, panes, tabs and active connections so they can identify the intended target before acting.
- Show which agent is requesting an action, which tool it wants to use and what the action will affect. Allow users to require confirmation for operations such as replacing files or running commands.
- Record the tool, target and outcome in an activity log. Keep credentials out of tool listings and log entries.

### Plugin tools and SDK

Extend the [plugin SDK](PLUGINS.md) so each plugin can register its own MCP tools with a name, description, parameters and result format. Make tools from enabled plugins available through the same server, subject to the same permissions as built-in tools.

For example, the disk usage analyzer could list the largest folders and the table viewer could describe columns. Document registration in the SDK and include a working example plugin.

**Verification.** Check that an agent can discover and call the example tool. Disable the plugin and check that the tool disappears and cannot be called by its previous name. Decline an operation that needs confirmation and check that the target stays unchanged and the log shows the refusal.

## 0.8.1 - MCP tools for file operations

### Finding and reading files

The initial scope covers local folders and connected remote storage. The exact tool list and parameters are still open.

- List drives, folders, file panes, their contents and the items selected by the user. Identify the pane and storage location for each selection.
- Read file contents and metadata, search by name or text and compare two folders. Include paths in results so an agent can distinguish files with the same name.

### File operations and transfers

Let agents create, copy, move and rename files and folders within the permissions granted by the user. Let them inspect the transfer queue, check progress and pause, resume or cancel a specific transfer.

**Verification.** Open a local folder and an SFTP folder side by side. Ask an agent to copy only the selected files, follow the transfer and compare the folders. Repeat with read-only access. Listing and comparison should still work, and the copy should leave the destination unchanged.

## 0.8.2 - MCP tools for terminals

### Connections and terminal tabs

The initial scope covers local terminals and remote sessions. The exact tool list and parameters are still open.

- List server folders, connection profiles and open terminals. Identify the window, pane and tab for each session without exposing saved passwords or private keys.
- Let agents open and close authorized connections and manage terminal tabs and panes. Preserve the target when the user switches to a different tab.

### Commands and results

Let agents list saved commands, run a command in one or more explicitly selected terminals and retrieve output and status for each session separately. Show the command and recipients when asking for confirmation.

**Verification.** Open three terminals. Ask an agent to run `hostname` in two of them and switch to the third tab before confirming. The agent should receive two results labeled by session. The third terminal should receive no input. Repeat and decline the request to check that no command runs.

## 0.9.0 - Local network and SMB shares

### Find computers on the local network

Itinavis already lists mounted network drives and recognizes Windows UNC paths. Let users find file servers without knowing the address or mapping a drive first.

1. Open **Network** in the left sidebar (proposed location). List computers that advertise file sharing on the local network. Let users refresh the list and filter by name.
2. Select a computer to see its shared folders. If the server requires authentication, ask for credentials when the user requests access.
3. Open a share in a file pane. Show the server and share name so that folders with the same name on different computers are easy to tell apart.

### Open SMB shares by name or address

Support Windows file sharing, Linux servers running Samba and Macs with SMB file sharing enabled. Make the same workflow available in Itinavis on Windows, Linux and macOS.

- If discovery is disabled or the server does not advertise itself, keep direct access available by name or IP address, for example `smb://files/projects`. On Windows, also accept `\\files\projects`.
- Let users browse and preview files, copy them between panes and make changes within their permissions. Keep read-only shares usable and explain when the server is unreachable or access is denied.
- Keep existing drive mappings and mounted folders available when the network list refreshes.

**Verification.** On a network with a Windows share, a Linux Samba share and a Mac sharing files over SMB, open two shares with the same name on different hosts. Check the host labels and copy a file from a read-only share to a writable one. Disable discovery for one server while keeping SMB available. Confirm that its share still opens by address.

## 0.9.1 - Remote file operations

### FTP and FTPS uploads

Extend the current read-only FTP and FTPS panes so users can copy files to a writable server folder from the other pane.

### WebDAV file locking

Let users lock a WebDAV file while editing and release the lock when finished. Explain when another user holds the lock.

### SCP transfers

Let users send and receive selected files over SCP through an SSH connection.

## 0.9.2 - Cloud storage

### Temporary credentials

S3 connections already accept temporary credentials. Renew them during long transfers when the provider supports renewal. If the user needs to sign in again, explain why the transfer stopped.

### Additional S3 bucket and version actions

Itinavis already lists buckets and lets users inspect, compare and export object versions. It can restore a previous version when the service and permissions allow it.

Identify which management actions are still missing from the S3 pane. Possible additions include creating a bucket and changing its versioning settings. The exact actions for buckets and individual versions are still open.

## 0.9.3 - Resuming remote transfers

### Interrupted SFTP transfers and multipart S3 uploads

After a restart, Itinavis can already resume an interrupted local copy. Extend recovery to SFTP transfers and multipart S3 uploads. Verify the source and previously transferred parts before resuming.

**Verification.** Interrupt a transfer and restart Itinavis. With an unchanged source, resume from the verified parts. If the source changed, stop before combining data from different versions.

## 0.9.4 - Scheduled folder synchronization

### Set up a schedule in the desktop app

The [CLI](crates/itinavis-cli/README.md) already saves schedules and checks whether a job is due with `--due`. In the desktop app, **Compare folders** lets users resolve conflicts by choosing a version or skipping an item.

Let users save a schedule for the two folders from the desktop app. Reuse the CLI job format and the existing review screen. Leave conflicts for the user to resolve before applying changes and keep confirmations for replacements and deletions.

## 0.10.0 - Photo previews

### RAW photo previews and other image formats

- Start with embedded previews for RAW photos in ARW, CR2, CR3, NEF, DNG, RAF, ORF, RW2 and PEF files. When a preview is available, the viewer will show it without processing the full RAW image.
- Add support for HEIF and HEIC photos, AVIF and JPEG XL (JXL).

## 0.10.1 - Document and table previews

### PDF on macOS and Linux

Bring the Windows PDF viewer's page navigation and zoom controls to macOS and Linux.

### Parquet, ORC and Avro tables

Extend the CSV, TSV and JSON Lines viewer to show rows and columns from Parquet, ORC and Avro files.

## 0.10.2 - Playback in the preview pane

### Video and animated images

The image viewer currently shows only the first frame of an animated GIF or WebP. Play videos and animated images automatically when the preview opens or the user selects another file in the open pane.

| Media | Playback |
| --- | --- |
| Video | A seek bar shows the current position. Drag it to jump to another point in the video. |
| Animated GIF, WebP and APNG | Frames play with the timing and loop count stored in the file. Animated images have no seek bar. |

## 0.10.3 - Saving edits

### Recover unsaved editor drafts

After a crash, offer to restore unsaved drafts the next time Itinavis starts.

### Uploading changes from an external editor

Itinavis already opens a temporary copy of a remote file in an external editor. When the editor saves it, check the remote version and offer to upload the changes. Warn before replacing a file that has changed on the server.

## 0.11.0 - SSH routes and tunnels

### Save a route through multiple jump hosts

Users can already build a route one connection at a time through an open SSH session. Let them save the ordered list of jump hosts in a profile and open the whole route in one step. Keep the individual host checks and the one-time connection option.

### Manage tunnels without reconnecting

Local, remote and SOCKS5 forwarding rules already start when the profile connects. List active tunnels by SSH session and let users start or stop individual tunnels without closing the session.

## 0.11.1 - SFTP command tab

### Commands on servers without a shell

The command line in an SFTP pane currently sends text to a linked SSH terminal draft. Add a dedicated tab that runs file commands through the current SFTP session even when the server does not allow shell access.

## 0.11.2 - Session automation

### Window and tab control from scripts

The CLI already runs batches of file operations. Let scripts control windows and tabs in the desktop app and react to session events. For example, a script could open an SFTP tab in the same window when an SSH session connects.

## 0.11.3 - Remote desktops on Windows

### RDP tabs

On Windows, open each RDP connection in a separate tab. Let users switch between the remote desktop, files and terminals without disconnecting the desktop session.

## 0.12.0 - Protecting settings

### Master password for settings

A master password can already protect stored credentials and SSH keys. The exported JSON file itself is unencrypted. Let users protect application settings with a master password and choose to encrypt the entire export, including server profiles and plugin preferences. Require the password to import a protected file and continue to accept plain JSON without one.

## 0.12.1 - Workspace settings in Git

### Syncing settings through Git

Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.

## 0.12.2 - Update channels after the website launch

### Stable and preview updates

Itinavis already checks for stable releases. After the Itinavis website launches, add a channel selector in settings. Keep the current behavior for the stable channel and also offer newer prereleases in the preview channel. Show the version and channel before the user starts an update.

## Possible issues

### Signature checks before publication

**CHECKING**

- [x] Release host - `uv run packaging/distribute.py verify v0.5.0` on `526a65d` reported `4 update signatures`. SHA-256 matched all eight GitHub assets. All four published signatures passed `--signed-packages` verification.
- [x] In the test, `publish` downloaded the draft and stopped on a corrupt signature. With valid signatures, publication followed verification.
- [ ] Release host - at the next release, check the `publish` log for `Verified 4 update signatures and matched all 8 GitHub draft files` before publication. GitHub Actions skipped both v0.5.0 and v0.5.1. No local publication log was available.

### Pinch to zoom in a terminal on Windows

**CHECKING**

Simulated pinch gestures worked in both directions in live PowerShell and SSH sessions. Pressing `Ctrl+0` restored the original grid. The manual check requires a touchpad that supports pinch to zoom.

- [ ] Windows 11 - open a local terminal and an SSH tab side by side. Point at the SSH terminal and pinch and spread two fingers without modifier keys. Only the SSH text should resize, without scrolling history or sending input to the shell. Press `Ctrl+0` and check that the profile font size returns.

### Terminal scrolling on Windows trackpads

Simulated gestures passed, but no physical trackpad was available. Scroll distance and momentum may differ from Windows Terminal. If scrolling feels too fast or too slow, adjust **Settings > Terminal > Scrollback speed > Manual**.

**Verification.** Match the line height in both terminals. Run `1..200` in local PowerShell and `seq 1 200` over SSH. Compare slow and fast gestures in both directions and note when motion stops. Repeat at 50% and 150%, then restore **System** and check that the original speed returns.

### Terminal scrolling on Linux

On X11, **System** uses the distance reported by the input library. In a test with 20 px lines, one wheel notch moved 3 lines in Itinavis and 5 in `xterm`. Setting **Settings > Terminal > Scrollback speed > Manual** to 167% matched `xterm` for both one notch and a burst of 20 (100 lines) locally and over SSH. Other terminals may use different defaults.

The Linux tests used simulated input. Scroll distance and momentum on a physical trackpad remain unverified.

**Verification.** Match the line height in Itinavis and the desktop terminal. Run `seq 1 200` locally and over SSH. Compare slow and fast gestures in both directions, including when motion stops. Repeat at 50% and 150%, then restore **System** and check that the original speed returns.
