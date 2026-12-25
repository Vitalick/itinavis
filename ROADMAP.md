English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.6.x | Project refactoring | [0.6.0](#060---project-refactoring) |
| 0.7.x | Docker and container terminals | [0.7.0](#070---docker-files-and-terminals) · [0.7.1](#071---other-container-runtimes) |
| 0.8.x | AI agents and plugins | [0.8.0](#080---ai-agent-integration) · [0.8.1](#081---mcp-tools-for-file-operations) · [0.8.2](#082---mcp-tools-for-terminals) |
| 0.9.x | File transfers, editing and storage | [0.9.0](#090---resuming-transfers) · [0.9.1](#091---saving-edits) · [0.9.2](#092---remote-file-operations) · [0.9.3](#093---cloud-storage) |
| 0.10.x | Folder synchronization | [0.10.0](#0100---scheduled-folder-synchronization) |
| 0.11.x | Settings protection and synchronization | [0.11.0](#0110---protecting-settings) · [0.11.1](#0111---workspace-settings-in-git) |
| 0.12.x | Photo, document and table previews | [0.12.0](#0120---photo-previews) · [0.12.1](#0121---document-and-table-previews) |
| 0.13.x | Media playback | [0.13.0](#0130---playback-in-the-preview-pane) |
| 0.14.x | SSH and SFTP connections | [0.14.0](#0140---ssh-routes-and-tunnels) · [0.14.1](#0141---sftp-command-tab) |
| 0.15.x | Automation | [0.15.0](#0150---session-automation) |
| 0.16.x | Remote desktops | [0.16.0](#0160---remote-desktops-on-windows) |
| 0.17.x | Update channels after the website launch | [0.17.0](#0170---update-channels) |

[Possible issues](#possible-issues)

## 0.6.0 - Project refactoring

### Review existing code against the project rules

Before adding Docker in 0.7.0 and AI agents in 0.8.0, review the entire workspace against [the project rules](AGENTS.md). Refactor existing code in small, testable changes that preserve behavior, settings and public contracts.

- Group each feature's OS implementations in sibling modules behind one shared Rust trait. Keep platform selection inside the feature and test the shared contract once. On Windows, macOS and Linux, repeat only checks that depend on the respective OS APIs, services or dependencies.
- Make the implementation of each UI element easy to find by name. Check that a search for the tab view leads to its renderer and that the close button's visibility flag is clearly distinct from the close action.
- Run the affected tests and compare behavior before and after each change. Record any platform checks that still need to run.

## 0.7.0 - Docker files and terminals

### Check and extend the plugin SDK

Before implementing the Docker plugin, check whether the [plugin SDK](PLUGINS.md) lets a native plugin open a virtual folder from the selected pane, list, preview and modify files, reuse the SSH connection behind an SSH or SFTP tab and open an interactive terminal. Keep passwords and private keys out of the plugin.

Reuse the filesystem and SSH APIs. Add only the missing operations to the SDK in this release. If an incompatible change is necessary, document which plugins it affects and how to migrate them.

### Register sidebar sections through the plugin SDK

The app currently creates the **Server list** and **Saved commands** buttons itself. The SDK's `menu` field identifies supported actions but cannot add a section to the left sidebar.

- Let a native plugin register a button and its panel alongside the two built-in lists. The plugin supplies a stable ID, localized title, icon, list or tree and actions for its items. The app renders the section and handles keyboard navigation, pinning and visibility.
- Let users open, pin and hide each section independently. Respect the existing sidebar visibility setting and keep the order and shortcuts of the two built-in lists.

**Verification.** Pin **Server list** and a plugin section. Disable the plugin and restart Itinavis. Its button and panel should disappear while **Server list** stays pinned. Re-enable the plugin and restart. Its button should appear exactly once.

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

### Terminal inside a running container

From **Containers** or the file pane, open an interactive terminal inside the selected container in a separate tab. Use the same local Docker instance or SSH connection as the file pane. Include the host and container names in the tab title.

Offer a terminal only for a running container with an available shell. For a stopped container or one without a shell, explain the limitation and keep supported file operations available. Omit the terminal action for volumes and images.

**Verification.** Open local and remote containers with the same name and different contents in a test file. From an SFTP tab, select the remote container in **Docker** and open a terminal. Switch to a local pane, return to the terminal and read the file. It should show the remote container's contents.

## 0.7.1 - Other container runtimes

### Terminals in running containers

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

## 0.9.0 - Resuming transfers

### Interrupted SFTP transfers and multipart S3 uploads

Resume interrupted SFTP transfers and multipart S3 uploads after restarting Itinavis. Verify the source and the parts already transferred before continuing.

**Verification.** Interrupt a transfer and restart Itinavis. With an unchanged source, resume from the verified parts. If the source changed, stop before combining data from different versions.

## 0.9.1 - Saving edits

### Draft recovery

After a crash, offer to restore unsaved drafts the next time Itinavis starts.

### Uploading changes from an external editor

When an external editor saves a temporary copy, check the remote version and offer to upload the changes. If the file changed on the server, warn the user before replacing it.

## 0.9.2 - Remote file operations

### FTP and FTPS uploads

Extend the current read-only FTP and FTPS panes so users can copy files to a writable server folder from the other pane.

### WebDAV file locking

Let users lock a WebDAV file while editing and release the lock when finished. Explain when another user holds the lock.

### SCP transfers

Let users send and receive selected files over SCP through an SSH connection.

## 0.9.3 - Cloud storage

### Temporary credentials

Renew temporary credentials automatically when the cloud provider supports renewal, so users can finish long transfers without signing in again.

### S3 buckets and object versions

Let users manage buckets and object versions from the S3 pane. Offer actions supported by the service and allowed for the current account.

## 0.10.0 - Scheduled folder synchronization

### Schedules and conflict review

Let users choose two folders and set a synchronization schedule in Itinavis. Show conflicting changes on both sides for review before applying them.

## 0.11.0 - Protecting settings

### Master password for settings

Add an optional master password to protect application settings and encrypt exported files, including server profiles and plugin preferences. Importing a protected file will require the password. Existing JSON files will still open without one.

## 0.11.1 - Workspace settings in Git

### Syncing settings through Git

Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.

## 0.12.0 - Photo previews

### RAW photo previews and other image formats

- Start with embedded previews for RAW photos in ARW, CR2, CR3, NEF, DNG, RAF, ORF, RW2 and PEF files. When a preview is available, the viewer will show it without processing the full RAW image.
- Add support for HEIF and HEIC photos, AVIF and JPEG XL (JXL).

## 0.12.1 - Document and table previews

### PDF on macOS and Linux

Extend the PDF viewer to macOS and Linux so users can preview a selected document in the file pane.

### Parquet, ORC and Avro tables

Show rows and columns from Parquet, ORC and Avro files in the table viewer.

## 0.13.0 - Playback in the preview pane

### Video and animated images

Play videos and animated images automatically when you open a preview or select another file with the preview pane open.

| Media | Playback |
| --- | --- |
| Video | A seek bar shows the current position. Drag it to jump to another point in the video. |
| Animated GIF, WebP and APNG | Frames play with the timing and loop count stored in the file. Animated images have no seek bar. |

## 0.14.0 - SSH routes and tunnels

### Multiple jump hosts

Let users specify an ordered chain of SSH jump hosts for a connection. Keep the individual host checks and the existing option to connect once through an open session.

### Active tunnels

List active tunnels by SSH session and let users manage a selected tunnel without closing the session.

## 0.14.1 - SFTP command tab

### Commands on servers without a shell

Open a command tab for the current SFTP connection even when the server does not allow shell access. Run file commands through SFTP in that session.

## 0.15.0 - Session automation

### Window and tab control from scripts

Let scripts control windows and tabs and react to session events. For example, a script could open an SFTP tab in the same window when an SSH session connects.

## 0.16.0 - Remote desktops on Windows

### RDP tabs

On Windows, open each RDP connection in a separate tab. Let users switch between the remote desktop, files and terminals without disconnecting the desktop session.

## 0.17.0 - Update channels

### Stable and preview updates

Add the channel selector to settings only after the Itinavis website launches. The stable channel should offer only stable releases. The preview channel should also offer newer prereleases. Show the version and channel before the user starts an update.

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
