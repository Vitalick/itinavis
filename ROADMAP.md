English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.6.x | Panes and tabs | [0.6.4](#064---panes-and-tabs) **DONE** |
| 0.7.x | Docker and container terminals | [0.7.0](#070---docker-in-the-file-manager) · [0.7.1](#071---container-terminals) |
| 0.8.x | AI agents and plugins | [0.8.0](#080---ai-agent-integration) · [0.8.1](#081---mcp-tools-for-file-operations) · [0.8.2](#082---mcp-tools-for-terminals) |
| 0.9.x | Network shares, storage and transfers | [0.9.0](#090---local-network-and-smb-shares) · [0.9.1](#091---remote-file-operations) · [0.9.2](#092---cloud-storage) · [0.9.3](#093---resuming-remote-transfers) · [0.9.4](#094---scheduled-folder-synchronization) |
| 0.10.x | File previews and editing | [0.10.0](#0100---photo-previews) · [0.10.1](#0101---document-and-table-previews) · [0.10.2](#0102---playback-in-the-preview-pane) · [0.10.3](#0103---saving-edits) |
| 0.11.x | Remote sessions and automation | [0.11.0](#0110---ssh-routes-and-tunnels) · [0.11.1](#0111---sftp-command-tab) · [0.11.2](#0112---session-automation) · [0.11.3](#0113---remote-desktops-on-windows) |
| 0.12.x | Settings and updates | [0.12.0](#0120---protecting-settings) · [0.12.1](#0121---workspace-settings-in-git) · [0.12.2](#0122---update-channels-after-the-website-launch) |

[Possible issues](#possible-issues)

## 0.6.4 - Panes and tabs

**DONE**

### Keep pane numbers stable when a preview opens

**DONE**

When a preview covers other panes, the numbers on the handles beside the tabs can change even though the workspace still uses the original numbers. Keep each pane's original number while the preview is open and after it closes, even if the preview moves or resizes the pane. Keep the numbers of covered panes reserved.

**Verification.** Arrange four panes in two rows, with 1 and 2 above 3 and 4. In pane 1, press **F3** on a file so the preview covers the right column. The left column should still show 1 and 3. Close the preview and check that all four panes show their original numbers.

### Show live previews only for background terminal tabs

**DONE**

Hovering over a background terminal tab can leave a blank area in the tooltip even when the terminal has visible output. Show the terminal screen there and update it as new output arrives. For the active tab in each pane and for locked terminals, keep the text tooltip without reserving space for a thumbnail.

**Verification.** Open two terminal tabs in one pane. Start a command that prints new lines periodically in the first tab, switch to the second and hover over the first. The thumbnail should show new lines without moving focus, changing command recipients or clearing the unread indicator. Switch back to the first tab and hover over it again. Only the text should appear, with no empty space below it.

### Switch the bottom command bar with the active tab

**DONE**

After switching from a terminal to a file tab, the bottom bar can still show **Recipients** and the terminal input field. When a file tab becomes active, immediately show its current folder, command field and actions, even if a terminal remains open in another pane. On a local file tab, the menu should include **Open terminal here**, **Choose shell and layout**, **Copy path** and **Clear command history for this tab**.

**Verification.** Select recipients in a terminal, leave a draft and switch to a local file tab. Check that **Copy path** copies the current folder and that a command entered in the file tab runs in that folder without reaching the selected terminals. Switch back to the terminal. The **Recipients** control, selection and terminal draft should be intact.

### Move a single-pane window by the pane handle

**DONE**

When a window has just one pane, dragging its numbered handle outside all Itinavis windows can leave the original window in place and show a second one. Move the window itself, just as when dragging its only tab. This should also work when the only pane contains multiple tabs. Keep the ability to drop the pane into another window. If other panes remain in the source window, keep detaching the dragged pane into a new window when dropped outside.

**Verification.** Detach a tab into a new window and drag its only pane by the numbered handle. The window count should stay the same throughout the drag and after release. Add a second tab to the same pane and repeat. Press **Esc** during a drag and check that the window returns to its original position with the tab order and active tab intact.

- [x] Windows - 0.6.4, native mouse capture and window movement passed with one and two tabs. The window count stayed fixed, Esc restored the position, docking transferred the tabs and detaching a pane from a split window still worked.
- [x] Linux - 0.6.4, all three native drag tests passed under X11 in Docker. Pointer capture held while the original window moved, Esc restored it and cross-window drops and pane detachment worked.
- [x] macOS - 0.6.4, native AppKit tests passed with the tab strip at the top and bottom. With one or two tabs, the original window followed the pointer without drifting during a pause. Esc restored its position. Docking preserved tab order and the active tab. A pane could still detach from a split window.

### Show terminal contents while dragging a tab or pane

**DONE**

When a terminal tab or a pane with an active terminal moves outside all Itinavis windows, the window under the pointer can show a blank area. Show the terminal's current screen there while the mouse button is down. Keep the lock screen visible for locked sessions. Check whether the blank area and the missing thumbnail on hover over a background tab share a cause.

**Verification.** Open two panes with several tabs in one of them. Print a recognizable line in a terminal in that pane. Drag its tab outside the window, check that the line is visible before releasing the mouse button and press **Esc**. With the terminal active, drag the whole pane by its handle. Check that the line is visible both during and after the move and that the same session still responds.

### Show the up-arrow tile only in the Itinavis style

**DONE**

The tile for navigating to the parent folder currently takes the first slot in every style. Keep it for keyboard navigation only in the **Itinavis** style. In **File Explorer**, **Finder** and **Places**, remove the tile from the icon grid and gallery strip. The first file or folder should take its place. Keep the navigation buttons and keyboard shortcuts for going up one level.

**Verification.** In a subfolder, use the **Itinavis** style, move the cursor to the up-arrow tile and switch styles. The cursor should no longer be on the hidden tile. Check that the first visible item can be selected and opened with the keyboard.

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
