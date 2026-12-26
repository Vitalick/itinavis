English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.6.x | Tabs, commands and search in panes | [0.6.3](#063---tabs-commands-and-search-in-panes) **DONE** |
| 0.7.x | Docker and container terminals | [0.7.0](#070---docker-in-the-file-manager) · [0.7.1](#071---container-terminals) |
| 0.8.x | AI agents and plugins | [0.8.0](#080---ai-agent-integration) · [0.8.1](#081---mcp-tools-for-file-operations) · [0.8.2](#082---mcp-tools-for-terminals) |
| 0.9.x | Network shares, storage and transfers | [0.9.0](#090---local-network-and-smb-shares) · [0.9.1](#091---remote-file-operations) · [0.9.2](#092---cloud-storage) · [0.9.3](#093---resuming-remote-transfers) · [0.9.4](#094---scheduled-folder-synchronization) |
| 0.10.x | File previews and editing | [0.10.0](#0100---photo-previews) · [0.10.1](#0101---document-and-table-previews) · [0.10.2](#0102---playback-in-the-preview-pane) · [0.10.3](#0103---saving-edits) |
| 0.11.x | Remote sessions and automation | [0.11.0](#0110---ssh-routes-and-tunnels) · [0.11.1](#0111---sftp-command-tab) · [0.11.2](#0112---session-automation) · [0.11.3](#0113---remote-desktops-on-windows) |
| 0.12.x | Settings and updates | [0.12.0](#0120---protecting-settings) · [0.12.1](#0121---workspace-settings-in-git) · [0.12.2](#0122---update-channels-after-the-website-launch) |

[Possible issues](#possible-issues)

## 0.6.3 - Tabs, commands and search in panes

**DONE**

### Reduce the height of the tab strip

**DONE**

Give each pane more room for content by reducing the vertical padding above and below the tab labels. Keep titles, status indicators and recipient underlines legible.

- Give both privilege badges, `ROOT` and `SUDO`, the same height and font weight as `LOCAL`. Keep the privilege warning prominent. If needed, use slightly smaller labels.
- Keep the **+** button immediately to the right of the last tab. Lower it slightly so the plus sign lines up vertically with the labels on both active and inactive tabs.

### Account for privilege badges when collapsing status labels to dots

**DONE**

The strip currently uses one width threshold for all tabs. An extra `ROOT` or `SUDO` badge leaves less room for the title, so the status badge collapses too late.

Decide when to replace `SSH`, `LOCAL` or another status label with a colored dot separately for each tab. Account for the actual width of the privilege badge and its spacing. Keep `ROOT` or `SUDO` readable and restore the full status label when there is room again. Preserve the current threshold on tabs without a privilege badge.

**Verification.** Open two equally wide SSH tabs with the same title, one with `ROOT` and one without. Narrow the pane gradually. The `SSH` label should turn into a dot on the `ROOT` tab first. Widen the pane and check that both labels return. Repeat with two SFTP tabs, one with `SUDO` and one without.

### Compact pane handle and drag cursor

**DONE**

Fit the pane number and grip into the shorter strip. Keep the number readable and let users drag the pane by either part of the handle. One option is to make the grip dots translucent and overlap them slightly with the number.

Show an open hand (`grab`) when hovering over the number or grip. Switch to a closed hand (`grabbing`) only while dragging the pane. On release or cancellation with **Esc**, restore the cursor for whatever is under the pointer.

### Drag a whole pane into a new window

**DONE**

Dragging a pane by its numbered handle currently shows the same miniature even outside the window. Use the same behavior as when dragging a tab out of a window.

- Inside the source window or over any other Itinavis window, keep the pane number, miniature tabs and drop highlight. Preserve the existing rules for swapping panes at the center and docking at an edge.
- As soon as the pointer leaves all Itinavis windows, show a full Itinavis window that follows the pointer while the mouse button is still down. Show one pane with all its tabs in their original order and the contents of the active tab.
- When the pointer returns to any Itinavis window, hide the moving window and show the miniature again. Allow repeated transitions during the same drag.
- Release outside to keep the new window with the entire pane. When the mouse button is released, fit the window within the display’s work area. Preserve the active tab, tab selection and running sessions. Press **Esc** to cancel and leave the original layout intact.

**Verification.** Open two windows. In the first, set up two panes, open three tabs in one pane and activate the middle tab. Drag that pane outside, over the second window and back out. The full window should give way to the miniature and then reappear. Release outside. Only one new window should remain, with all three tabs in one pane and the middle tab active.

- [x] Windows - 0.6.3, `detach_pane_after_crossing_another_window` preserved all three tabs, the middle active tab and the selection after returning over a second window. Escape and edge docking passed. After both detaching and docking, the original SSH shell in a local Docker container accepted a command and returned the variable set before the move.
- [x] Linux - 0.6.3, `detach_pane_after_crossing_another_window` passed under X11 in Docker. The preview followed the pointer, returned to a miniature and reopened. Escape and release both passed.
- [x] macOS - 0.6.3, AppKit captured the release outside the source window. Replaying the drag across the second window in GPUI switched the preview to a miniature and back. **Esc** restored the layout. Releasing near the lower-right corner kept the new window on screen. All three tabs, the active middle tab, the selection and the same local `sh` process survived detaching and docking.

### Place the file preview across the entire opposite side

**DONE**

With one tall pane on the left and two stacked panes on the right, opening a preview from the upper-right pane currently splits that pane again. Use the full left side for the preview and keep both right panes at their original size.

Apply the same default placement to **Quick view** (the eye button or **Ctrl+Q**) and **Preview** (**F3**) when it opens the built-in viewer. Choose the direction from the shape of the Itinavis window.

| Window | Preview placement |
| --- | --- |
| Wider than tall | If the file list is on the right, show the preview on the left, and vice versa. Extend the shared divider to the top and bottom of the workspace so the preview fills the opposite column. |
| Taller than wide | If the file list is at the top, show the preview at the bottom, and vice versa. Extend the shared divider to both sides of the workspace so the preview fills the opposite row. |

- If several panes occupy the opposite column or row, temporarily cover them with one continuous preview. Keep their tabs and sessions open.
- If the dividers are offset, use the boundary directly across from the source. Temporarily resize the other panes on the source side to meet that boundary.
- Only if there is no pane opposite in the chosen direction, split the available space roughly in half, side by side in a wide window or one above the other in a tall window.
- On close, restore the original panes, divider positions, active tabs and file selections. Keep the temporary layout out of saved workspaces.

**Verification.** In a wide window with four panes, place the bottom row’s vertical divider slightly to the left of the top row’s divider. Select a file in the upper-right pane and open **Quick view**. The preview should span both left panes down to the bottom edge. The lower-right pane should narrow to line up with the upper-right pane. Press **Esc** and check that the two dividers return to their original offsets.

### Preview a terminal by hovering over its tab

**DONE**

Add a small live preview of the terminal screen to the existing tab tooltip. Update it as new output arrives, even for a background tab. Hide the preview when the pointer leaves the tab. Keep the existing text hints and leave all other tab types unchanged.

Hovering must preserve the active tab, keyboard focus, unread output indicator and command recipients. Never show the contents of a locked terminal.

**Verification.** Run a command that prints the time every second in terminal A, then switch to B in the same pane. With **Visible** selected, hover over A. The time should advance in the preview while B remains the only recipient in that pane. Lock A, return to B and hover over A again. No terminal output should be visible in the tooltip.

### Keep command recipients in sync with visible terminals

**DONE**

Currently, **Visible** selects terminals only once. In **Recipients**, keep the chosen dynamic button pressed until the user switches modes or selects recipients manually. Keep the checkboxes, tab underlines and actual destinations in sync for both commands and direct input.

| Selection | What happens when tabs or panes change |
| --- | --- |
| **Active** (default) | Send only to the active terminal. Follow it as focus moves between tabs and panes. |
| **Visible** | Include only the terminal currently shown in each visible pane of this window. Update the set as tabs or the layout change. Skip hidden tabs, file tabs, locked and disconnected terminals. Moving focus alone keeps the same set. |
| Manual selection | Switch to manual selection when the user checks or unchecks a terminal or pane, clicks **Select all** or **Clear all**, or chooses **Send commands here**. Neither dynamic button stays pressed. Keep the chosen recipients, including an empty selection, when switching tabs. |

Clicking **Active** or **Visible** replaces any previous selection immediately and resumes automatic updates, even if the same terminals are already checked.

**Verification.** Open terminals A, B and C in one pane and D in another. With A and D visible, choose **Visible** and send a command. Only A and D should receive it. Switch from A to B and send again. **Visible** should stay pressed and only B and D should receive the command. Click **Clear all**, switch to C and check that no recipients are selected. Choose **Active** and switch to D. Only D should be selected.

### Use one search field for file names and text

**DONE**

**Filter by name** and **Find files** currently put search options in separate checkboxes. Reuse the search field from the text editor and terminal. Keep the same inline buttons, tooltips and pressed states, showing only the options that apply to each field.

| Field | Inline controls |
| --- | --- |
| **Filter by name** (**Ctrl+F12**, **⌘F12** on Mac), **File name** and **Filter results** in **Find files** | **Match case**, **Exact match**, **Regular expression** |
| **Text or byte pattern** in text mode, text preview, editor and terminal search | **Match case**, **Whole words**, **Regular expression** and **Insert newline** |

Keep the existing shared **Match case** setting for names and text in **Find files**. In plain text, `*`, `?` and `+` are literal characters. Keep **Hex** and its byte syntax, including `??` for any byte. Leave the other search options and **Plugins** unchanged.

Clarify the **Look in** hint. An empty field searches the current folder. Separate file and folder paths with semicolons or enter `@list.txt` for a file with one path per line. Keep paths separate from name masks.

### Match part or all of a file name

**DONE**

Replace **Partial match** with **Exact match**, off by default. With it off, treat each name mask as if it had a `*` on both sides. With it on, the mask must match the entire name including the extension. Explicit wildcards still work. For example, `*.txt` matches both `report.txt` and `report.txt.bak` by default, but only `report.txt` with **Exact match** on.

| Name mask | Meaning | Example with **Exact match** on |
| --- | --- | --- |
| `*` | Zero or more characters | `log*.txt` matches `log.txt` and `log12.txt`. |
| `?` | Exactly one character | `log?.txt` matches `log1.txt` and skips `log12.txt`. |
| `+` | One or more characters | `log+.txt` matches `log12.txt` and skips `log.txt`. |
| `\*`, `\?`, `\+` | A literal asterisk, question mark or plus sign | `C\+\+.txt` matches `C++.txt`. |

With **Regular expression** on, disable **Exact match** and use the expression as entered. Only regex rules apply to `*`, `?` and `+`. Keep multiple masks and exclusions working. Map saved filters and search templates with **Partial match** on to **Exact match** off and vice versa.

**Verification.** In **Filter results**, check both uses of the backslash. The name mask `C\+\+.txt` should match `C++.txt`. The Windows path mask `C:\logs\*.txt` should still match `C:\logs\report.txt`.

### Make the top-right Find button follow the active pane

**DONE**

The magnifying glass in the top-right corner currently opens **Find files** even while viewing or editing a document and is disabled in terminals. Give it the same search target as **Edit > Find**. Update the action, tooltip, shortcut and pressed state when the active pane, tab or document mode changes.

| Active view | What **Find** opens |
| --- | --- |
| File list | **Find files** in the current folder |
| Unlocked terminal | Search in that terminal’s output and scrollback |
| **Preview** of a text file | Search in the text currently displayed, including a preview of an unsaved draft |
| **Edit** | Search in the current document, including unsaved edits |

For text searches, keep the top-right button and the local **Find** button in sync. Both stay pressed while Find is open and either can close it. Keep the dedicated **Find files** command and **Alt+F7** available wherever they work today. Preserve terminal shortcuts and keep locked output private.

### Use the full search bar in text preview

**DONE**

Add **Find** to the **Preview** toolbar. This button, the top-right magnifying glass and **Ctrl+F** (**⌘F** on Mac) should all open the same search bar used in the editor and terminal. Replace the limited preview search with the shared text controls, including **Regular expression**. Highlight matches, show the current match and total count, enable navigation in both directions and report invalid expressions. Keep preview read-only.

### Toggle Find and Replace in the editor

**DONE**

Keep **Find** and **Replace** on the editor toolbar and in **More** when space is tight. Remove the separate **Find regex** and **Replace all by regex** actions. Use **Regular expression** inside the search field for both modes. Keep **Replace** and **Replace all** inside the bar for applying changes to editable text.

- Click **Find** to open just the search row or **Replace** to open both rows. Only the button for the current mode stays pressed. Opening replacement leaves the document unchanged.
- Click the other button to switch modes without losing the query or its options. Clicking the pressed button again closes the entire bar.
- Update the buttons when the user changes modes through menus, shortcuts or the arrow that expands or collapses the replacement row. Keep **×** and **Esc** available to close the bar and release both buttons.

**Verification.** Add `item42` to an unsaved draft and switch to **Preview**. Open search with the top-right button, enable **Regular expression** and find `item[0-9]+`. The match should be highlighted in the preview without opening a file search tab. Close search using the preview toolbar. Return to **Edit** and click **Find**, **Replace**, then **Replace** again. The pressed state should move from **Find** to **Replace**, then clear as the entire bar closes. The draft should remain unchanged.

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
