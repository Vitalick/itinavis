English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.6.x | Files, servers and commands | [0.6.6](#066---navigation-and-actions-in-lists) **CHECKING** |
| 0.7.x | Connections and file transfers | [0.7.0](#070---connections-and-file-transfers) **CHECKING** |
| 0.8.x | Docker and container terminals | [0.8.0](#080---docker-in-the-file-manager) · [0.8.1](#081---container-terminals) |
| 0.9.x | AI agents and plugins | [0.9.0](#090---ai-agent-integration) · [0.9.1](#091---mcp-tools-for-file-operations) · [0.9.2](#092---mcp-tools-for-terminals) |
| 0.10.x | Network shares, storage and transfers | [0.10.0](#0100---local-network-and-smb-shares) · [0.10.1](#0101---remote-file-operations) · [0.10.2](#0102---cloud-storage) · [0.10.3](#0103---resuming-remote-transfers) · [0.10.4](#0104---scheduled-folder-synchronization) |
| 0.11.x | File previews and editing | [0.11.0](#0110---photo-previews) · [0.11.1](#0111---document-and-table-previews) · [0.11.2](#0112---playback-in-the-preview-pane) · [0.11.3](#0113---saving-edits) |
| 0.12.x | Remote sessions and automation | [0.12.0](#0120---ssh-routes-and-tunnels) · [0.12.1](#0121---sftp-command-tab) · [0.12.2](#0122---session-automation) · [0.12.3](#0123---remote-desktops-on-windows) |
| 0.13.x | Settings and updates | [0.13.0](#0130---protecting-settings) · [0.13.1](#0131---workspace-settings-in-git) · [0.13.2](#0132---update-channels-after-the-website-launch) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.6.6 - Navigation and actions in lists

**CHECKING**

### Separate workspace and keyboard handling from application startup

**DONE**

Move `Workspace`, `QuickView` and `FileSlot` into separate modules in `itinavis-ui`. Keep application startup in `main.rs`, actions and key bindings in `actions.rs` and file list handlers in `workspace/file_area.rs`. Preserve existing shortcuts, keyboard focus, quick view and tab transfers between windows.

### Jump to a file by the first letter of its name

**DONE**

With the file list focused, press a letter to move the cursor to the first visible name starting with that letter. If the current name already starts with the letter, move to the next match in the displayed order. Wrap to the first match after the last one. Leave the cursor in place if nothing matches.

Handle each press independently so repeated presses cycle through matches. Keep marked items intact and let text fields, the terminal and existing shortcuts handle their own input.

### Choose the file drop operation with modifier keys

**CHECKING**

While dragging files between panes, over folders and onto tabs, show the operation that will run on release. Respect the desktop conventions of the current platform. On Windows, Ctrl requests a copy, Shift a move and Alt or Ctrl+Shift a shortcut. Recalculate when modifiers change. Respect the source and destination capabilities, including remote folders. Reject unsupported operations without silently changing them. Keep confirmation, conflict handling and cancellation.

- [x] Windows - 0.6.6, 12 `file_drag` tests passed, including OLE effect changes, cancellation and shortcut creation without overwrites.
- [ ] macOS - on 0.7.0 drag between panes, onto a folder and onto a tab in one window. Release with Option, Command and Command+Option. Expect a copy, a move and a symbolic link respectively.
- [x] Linux - 0.6.6, isolated Docker check. Ctrl+Shift selected a symbolic link and repeating the operation created a second link without overwriting the first.

### Organize servers and saved commands directly in their lists

**DONE**

Drag servers, commands and their folders to move them, even with modifiers held. Show the destination folder or insertion line before release. Prevent moves into a folder's own subtree. Allow manual ordering and resetting it to alphabetical order. Keep logical sorting where available.

Click an already selected name once or press F2 to rename it in place. Enter accepts the edit and Escape cancels it. Keep double-click activation, selection, folder expansion and dragging separate from renaming.

### Duplicate, find and connect to saved servers

**DONE**

- Add **Duplicate…** to the server menu. Select the suggested unique name in a dialog with editable name, host and port. Keep the original unchanged and inherit other applicable settings.
- Keep the live filter. Add a separate **Find…** dialog with independent options for server name, host, description, folder name and case sensitivity. **Find next** reveals each match in the tree.
- Keep existing server and folder menus. Offer terminal, SFTP, file transfer and combined sessions where supported, opening in tabs, a new window or a new tab group. Support connecting a folder in tabs, quick connect, creating servers and folders, cut, copy, copy path, paste, delete, rename, desktop shortcuts, properties, export and XML import.
- Include expand and collapse all, refresh, alphabetical, logical and manual order, descriptions and transfer session visibility. Give common actions toolbar buttons with tooltips. Keep secondary actions accessible in narrow panels.

- [x] Windows - 0.6.6, verified search, menus and duplication in a test catalog. A temporary Shell link preserved the workspace path and server ID.
- [x] Linux - 0.6.6, checked the `.desktop` writer in Docker, including argument escaping and permissions.

### Identify pinned commands and use the same menu everywhere

**DONE**

Only show the folder path if another pinned command has the same name. Pinning both copies shows `Default/SomeCommand` and `Extended/SomeCommand`. Unpinning either leaves `SomeCommand`. Right-clicking a pin opens the same menu for that command as in the list, even when the sidebar is closed.

Show full labels whenever space allows. If the pins overflow, scroll horizontally as in the tab strip, with the scrollbar at the bottom. Truncate only labels wider than the space available for a single command.

### Manage and send saved commands

**DONE**

Keep existing command and folder actions, including insertion into the draft. Offer sending to the active session, all sessions, selected tab groups or visible sessions. Include new command and folder, cut, copy, paste, delete, rename, expand and collapse all and command properties. Add common actions to the toolbar with shortcuts and tooltips.

Extend command properties with a function selector, sending a string, description, icon color, tooltip toggle, clear action and inline escape help. Support carriage return, newline, backslash, one-second pause, tab, clipboard contents, Escape and Backspace. Keep existing literal commands, parameters and syntax highlighting intact.

### Quick connect and connection settings

**DONE**

- On the start page put **Quick connect** above the `user@host:22` field. Pressing `Enter` or clicking the lightning bolt on the right starts the connection immediately. Default to SSH on port 22. Keep host verification and credential prompts.
- Put the chain button **Connect…** (`Alt+Shift+Q`) on its own row below the field. Fill in the protocol, host, user and port from the address already entered. Wait for confirmation and preserve the original input on cancellation. Offer terminal and SFTP modes, authentication, saved credentials, route options, a new tab or adjacent pane, optional profile saving and opening the form at startup.
- In the server list and by Search at the top right, the lightning bolt opens the compact **Quick connect** dialog (`Alt+Q`). Show both actions with shortcuts on the down arrow or right-click of the lightning bolt. Keep both in the new tab menu and under **File > Network**. Keep the server filter separate.

### Remove the tab menu arrow

**DONE**

Remove the arrow button from the tab strip. Keep the tab context menu and provide the list of tabs and pane actions by right-clicking **+**.

### Manage SSH agent keys and saved credentials from Tools

**CHECKING**

- List the keys loaded in the SSH agent by type, comment and fingerprint. Add a key from a file or unload the selected identity without deleting its file. Explain when the agent is unavailable.
- List saved credentials by title, username and authentication method. Allow adding, editing, changing the password and deleting individual entries. Use them in the full connection form. Keep passwords in the system credential store and out of lists and exports.
- Group keyboard shortcuts, key management and settings transfer in the top menu. Preserve access to existing actions.

- [x] Windows - 0.6.6, the test agent added and unloaded a temporary key. The password rotation test checked Credential Manager, absence of the password in JSON and deletion of the entry.
- [ ] Windows - 0.7.0, in a test account running the OpenSSH agent service, use Tools to add and unload a disposable key over the named pipe. Its file must remain on disk.
- [x] Linux - 0.6.6, in Docker the plugin loaded, identified by fingerprint and unloaded a temporary key via a disposable OpenSSH agent socket. A missing socket returned a connection error.
- [ ] macOS - 0.7.0, with a disposable agent and `SSH_AUTH_SOCK` set, check adding and unloading a test key over the socket. Stopping the agent should display an availability error.

### Find individual settings in an expandable tree

**DONE**

Search section names, control labels and descriptions. Reveal matching branches and highlight the matching settings on the selected page. Clearing the search restores the normal tree. Allow nested sections to be expanded and collapsed. List each plugin under **Plugins** and open its settings directly from the tree. Keep access to plugin management and pending edits when switching pages.

### Limit update downloads to the current platform

**DONE**

Check for updates using release metadata and the required signature data. Fetch the selected installer for this OS and architecture only when needed. Do not fetch installers for other platforms or download the same file twice as part of one update. Keep integrity and signature checks before installation.

### Reuse action icons in context menus

**DONE**

Show the same icons in Itinavis menus as on the corresponding buttons for files, servers, commands and terminal actions. Include cut, copy, paste, rename and delete. Keep shortcuts, disabled states and check marks visible. Leave native system menus under the control of the operating system.

### Keep actions for selected servers and commands beside Delete

**DONE**

In both list headers place new item, new folder, import and refresh to the left of the gear. Keep the panel pin and close controls. Group clipboard, duplicate or pin, edit and delete buttons on the selection row above each tree. Before Cut, place the Quick connect button with its dropdown for servers and Send command for a single command to the active terminal. Keep Find by the filter. Keep the counter and bulk connections next to the selection row. Preserve actions in narrow sidebars.

## 0.7.0 - Connections and file transfers

**CHECKING**

| Status | Verification for 0.7.0 |
| --- | --- |
| Verified on Linux | Drops from an X11 file manager, workspace encryption and CLI access checks in Docker. |
| Needs macOS | Drops [within a window](#choose-the-file-drop-operation-with-modifier-keys), between windows and from Finder, Keychain, the native password submenu and the [SSH agent](#manage-ssh-agent-keys-and-saved-credentials-from-tools). |
| Needs a separate Windows account | Load and unload a test key through the [OpenSSH agent service](#manage-ssh-agent-keys-and-saved-credentials-from-tools). |

For SSH servers, opening SFTP and connecting for file transfer open the same file pane. The [dedicated SFTP command tab](#0121---sftp-command-tab) remains scheduled for 0.12.1.

### Drag files between Itinavis windows

**CHECKING**

Use the modifier keys held at release when dropping onto a pane, folder or tab in another window. Keep confirmation and cancellation.

- [x] Windows - 0.7.0, tested Explorer drops and transfers across panes, folders, tabs and windows, including modifier changes with a stationary pointer and cancellation before confirmation.
- [ ] macOS - on 0.7.0 drag a local file between Itinavis windows. Verify AppKit copies with Option, moves with Command and creates a link with Command+Option. Cancel and check the source is unchanged.

### Drag files from the desktop file manager

**CHECKING**

Honor modifier keys at release when dragging from the desktop file manager into Itinavis. Show the pending action and reject unsupported operations. Keep confirmation and cancellation and prevent duplicate deletion by the source.

- [x] Linux - 0.7.0 in Docker with Xvfb and PCManFM 1.3.2. Changing keys without moving the mouse, cancellation, Ctrl to copy, Shift to move and Ctrl+Shift to create a symbolic link passed. File contents and the link target matched. Only a confirmed move removed the original.
- [ ] macOS - on 0.7.0 drag a file from Finder onto an Itinavis folder and tab. Change modifiers before release. Option copies, Command moves and Command+Option creates a link. Cancel and check the source is unchanged. Resize the window and check typing and mouse input in the pane to verify the AppKit drop view still fits.

### Keep the address when Quick connect fails

**DONE**

On the start page and in Quick connect (Alt+Q), keep an invalid address, explain the error beside it and let the user correct it. Preserve direct submission by Enter or lightning bolt and reuse the address in Connect… (Alt+Shift+Q).

- [x] Windows - 0.7.0, pressing Enter or the lightning bolt with an invalid port or malformed address keeps the original text, shows an error and returns focus to the field.
- [x] Windows - 0.7.0, verified DNS errors at the original field, preservation of edits on a late response, retry and transfer of partial addresses from Alt+Q to Alt+Shift+Q.

### Open Quick connect from the window title bar

**DONE**

Clicking the lightning bolt next to Search must open the host field directly. Keep the arrow and right-click menu available. Windows treated the button as a window drag area.

- [x] Windows - 0.7.0, both buttons returned `HTCLIENT` for `WM_NCHITTEST` in an English and a Russian D3D11 test window. The lightning bolt opened the host field. The arrow and right-click opened the menu.

### Choose the session type in Connect

**DONE**

Offer all enabled connection types from the same Connect… dialog, including Telnet, Telnet over TLS, TCP, serial ports and pipes. Remove the separate stream launcher from the start page. Keep existing session options and the chosen pane.

### Inspect a server folder and focus either filter

**DONE**

Give a folder its own properties with its location, contents and access to settings for the servers inside it. Keep inline rename and moving the folder separate. Use Alt+I for the server filter and Alt+Y for saved commands, showing the list when needed.

### Use existing icons in context menus

**DONE**

Reuse existing button icons for matching menu items, including operations on folders and selections. Preserve check marks, keyboard hints and disabled states.

### Save credentials in the system store on all desktops

**CHECKING**

Support named logins and saved connection passwords with Secret Service on Linux and Keychain on macOS alongside Windows Credential Manager. Allow changing and forgetting a password. If the store is unavailable, report it and never fall back to plaintext.

- [x] Windows - 0.7.0, verified passphrase reuse across profiles and the write, read, change and delete operations on test records in Credential Manager.
- [x] Linux - 0.7.0, wrote, replaced, read and removed test secrets in an isolated Secret Service collection in Docker.
- [ ] macOS - run the same store tests with a login Keychain, verify changing and forgetting a named password and handling denied access. The Keychain service requires macOS.

### Create and convert SSH keys

**DONE**

Use Tools to generate Ed25519, ECDSA P-256 or RSA 4096 key pairs, convert private keys to OpenSSH or extract public keys from OpenSSH and X.509 certificates. Select a new file and preserve originals. In the assistant, verify the SHA256 fingerprint and copy the public key for manual installation.

### Change saved passwords from Tools

**CHECKING**

Choose a saved password account by title in Tools and change its stored password. Keep the existing agent and account managers, profile-specific terminal key bindings and shortcut reference.

- [x] Windows - 0.7.0, verified the registered Tools actions and replacement of a password using a temporary account.
- [ ] macOS - in the native application menu, open Tools > Change saved password after adding a test password account. Verify the title, cancel editing, remove the test account and check the AppKit submenu refreshes.

### Master password for active settings

**DONE**

Optionally encrypt the current workspace settings. Ask for the password before reading profiles or restoring tabs. Leave files unchanged on a wrong password or cancellation. Allow changing and removing protection. Keep normal startup for unprotected profiles and a separate password for exported copies.

- [x] Windows - 0.7.0, verified startup with no password, setting a password from Tools, cancelling the prompt, incorrect and correct passwords on startup, rotation and removal. The export password is independent.
- [x] Windows and Linux - 0.7.0, verified encryption of existing and new files, resuming an interrupted conversion, blocking writes before unlock and refusing redirected input in the CLI.

### Protect and transfer settings files

**DONE**

Export selected settings as JSON from Tools and set, change or remove the file password. Keep plain and protected imports, XML and legacy settings imports. Preserve the original data on cancellation or incorrect password. Import SSH and SFTP addresses from text lists and tables with headers and review the profiles and duplicates before applying.

## 0.8.0 - Docker in the file manager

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

## 0.8.1 - Container terminals

### Terminal inside a running container

From **Containers** or the file pane, open an interactive terminal inside the selected container in a separate tab. Use the same local Docker instance or SSH connection as the file pane. Include the host and container names in the tab title.

Offer a terminal only for a running container with an available shell. For a stopped container or one without a shell, explain the limitation and keep supported file operations available. Omit the terminal action for volumes and images.

**Verification.** Open local and remote containers with the same name and different contents in a test file. From an SFTP tab, select the remote container in **Docker** and open a terminal. Switch to a local pane, return to the terminal and read the file. It should show the remote container's contents.

### Other container runtimes

Explore which other container runtimes can open an interactive terminal in a selected running container. Check whether the Docker workflow for selecting a host and container can be reused locally and over SSH.

## 0.9.0 - AI agent integration

### Built-in MCP server

Let external AI agents connect to Itinavis through the Model Context Protocol (MCP). In settings, let users enable and configure the server, review available tools and choose which ones an agent can use.

- Let agents list accessible windows, panes, tabs and active connections so they can identify the intended target before acting.
- Show which agent is requesting an action, which tool it wants to use and what the action will affect. Allow users to require confirmation for operations such as replacing files or running commands.
- Record the tool, target and outcome in an activity log. Keep credentials out of tool listings and log entries.

### Plugin tools and SDK

Extend the [plugin SDK](PLUGINS.md) so each plugin can register its own MCP tools with a name, description, parameters and result format. Make tools from enabled plugins available through the same server, subject to the same permissions as built-in tools.

For example, the disk usage analyzer could list the largest folders and the table viewer could describe columns. Document registration in the SDK and include a working example plugin.

**Verification.** Check that an agent can discover and call the example tool. Disable the plugin and check that the tool disappears and cannot be called by its previous name. Decline an operation that needs confirmation and check that the target stays unchanged and the log shows the refusal.

## 0.9.1 - MCP tools for file operations

### Finding and reading files

The initial scope covers local folders and connected remote storage. The exact tool list and parameters are still open.

- List drives, folders, file panes, their contents and the items selected by the user. Identify the pane and storage location for each selection.
- Read file contents and metadata, search by name or text and compare two folders. Include paths in results so an agent can distinguish files with the same name.

### File operations and transfers

Let agents create, copy, move and rename files and folders within the permissions granted by the user. Let them inspect the transfer queue, check progress and pause, resume or cancel a specific transfer.

**Verification.** Open a local folder and an SFTP folder side by side. Ask an agent to copy only the selected files, follow the transfer and compare the folders. Repeat with read-only access. Listing and comparison should still work, and the copy should leave the destination unchanged.

## 0.9.2 - MCP tools for terminals

### Connections and terminal tabs

The initial scope covers local terminals and remote sessions. The exact tool list and parameters are still open.

- List server folders, connection profiles and open terminals. Identify the window, pane and tab for each session without exposing saved passwords or private keys.
- Let agents open and close authorized connections and manage terminal tabs and panes. Preserve the target when the user switches to a different tab.

### Commands and results

Let agents list saved commands, run a command in one or more explicitly selected terminals and retrieve output and status for each session separately. Show the command and recipients when asking for confirmation.

**Verification.** Open three terminals. Ask an agent to run `hostname` in two of them and switch to the third tab before confirming. The agent should receive two results labeled by session. The third terminal should receive no input. Repeat and decline the request to check that no command runs.

## 0.10.0 - Local network and SMB shares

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

## 0.10.1 - Remote file operations

### FTP and FTPS uploads

Extend the current read-only FTP and FTPS panes so users can copy files to a writable server folder from the other pane.

### WebDAV file locking

Let users lock a WebDAV file while editing and release the lock when finished. Explain when another user holds the lock.

### SCP transfers

Let users send and receive selected files over SCP through an SSH connection.

## 0.10.2 - Cloud storage

### Temporary credentials

S3 connections already accept temporary credentials. Renew them during long transfers when the provider supports renewal. If the user needs to sign in again, explain why the transfer stopped.

### Additional S3 bucket and version actions

Itinavis already lists buckets and lets users inspect, compare and export object versions. It can restore a previous version when the service and permissions allow it.

Identify which management actions are still missing from the S3 pane. Possible additions include creating a bucket and changing its versioning settings. The exact actions for buckets and individual versions are still open.

## 0.10.3 - Resuming remote transfers

### Interrupted SFTP transfers and multipart S3 uploads

After a restart, Itinavis can already resume an interrupted local copy. Extend recovery to SFTP transfers and multipart S3 uploads. Verify the source and previously transferred parts before resuming.

**Verification.** Interrupt a transfer and restart Itinavis. With an unchanged source, resume from the verified parts. If the source changed, stop before combining data from different versions.

## 0.10.4 - Scheduled folder synchronization

### Set up a schedule in the desktop app

The [CLI](crates/itinavis-cli/README.md) already saves schedules and checks whether a job is due with `--due`. In the desktop app, **Compare folders** lets users resolve conflicts by choosing a version or skipping an item.

Let users save a schedule for the two folders from the desktop app. Reuse the CLI job format and the existing review screen. Leave conflicts for the user to resolve before applying changes and keep confirmations for replacements and deletions.

## 0.11.0 - Photo previews

### RAW photo previews and other image formats

- Start with embedded previews for RAW photos in ARW, CR2, CR3, NEF, DNG, RAF, ORF, RW2 and PEF files. When a preview is available, the viewer will show it without processing the full RAW image.
- Add support for HEIF and HEIC photos, AVIF and JPEG XL (JXL).

## 0.11.1 - Document and table previews

### PDF on macOS and Linux

Bring the Windows PDF viewer's page navigation and zoom controls to macOS and Linux.

### Parquet, ORC and Avro tables

Extend the CSV, TSV and JSON Lines viewer to show rows and columns from Parquet, ORC and Avro files.

## 0.11.2 - Playback in the preview pane

### Video and animated images

The image viewer currently shows only the first frame of an animated GIF or WebP. Play videos and animated images automatically when the preview opens or the user selects another file in the open pane.

| Media | Playback |
| --- | --- |
| Video | A seek bar shows the current position. Drag it to jump to another point in the video. |
| Animated GIF, WebP and APNG | Frames play with the timing and loop count stored in the file. Animated images have no seek bar. |

## 0.11.3 - Saving edits

### Recover unsaved editor drafts

After a crash, offer to restore unsaved drafts the next time Itinavis starts.

### Uploading changes from an external editor

Itinavis already opens a temporary copy of a remote file in an external editor. When the editor saves it, check the remote version and offer to upload the changes. Warn before replacing a file that has changed on the server.

## 0.12.0 - SSH routes and tunnels

### Save a route through multiple jump hosts

Users can already build a route one connection at a time through an open SSH session. Let them save the ordered list of jump hosts in a profile and open the whole route in one step. Keep the individual host checks and the one-time connection option.

### Manage tunnels without reconnecting

Local, remote and SOCKS5 forwarding rules already start when the profile connects. List active tunnels by SSH session and let users start or stop individual tunnels without closing the session.

## 0.12.1 - SFTP command tab

### Commands on servers without a shell

The command line in an SFTP pane currently sends text to a linked SSH terminal draft. Add a dedicated tab that runs file commands through the current SFTP session even when the server does not allow shell access.

## 0.12.2 - Session automation

### Window and tab control from scripts

The CLI already runs batches of file operations. Let scripts control windows and tabs in the desktop app and react to session events. For example, a script could open an SFTP tab in the same window when an SSH session connects.

## 0.12.3 - Remote desktops on Windows

### RDP tabs

On Windows, open each RDP connection in a separate tab. Let users switch between the remote desktop, files and terminals without disconnecting the desktop session.

## 0.13.0 - Protecting settings

Protection of active settings moved to [0.7.0](#master-password-for-active-settings).

## 0.13.1 - Workspace settings in Git

### Syncing settings through Git

Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.

## 0.13.2 - Update channels after the website launch

### Stable and preview updates

Itinavis already checks for stable releases. After the Itinavis website launches, add a channel selector in settings. Keep the current behavior for the stable channel and also offer newer prereleases in the preview channel. Show the version and channel before the user starts an update.

## Possible issues

### Signature checks before publication

**DONE**

- [x] Release host - `uv run packaging/distribute.py verify v0.5.0` on `526a65d` reported `4 update signatures`. SHA-256 matched all eight GitHub assets. All four published signatures passed `--signed-packages` verification.
- [x] In the test, `publish` downloaded the draft and stopped on a corrupt signature. With valid signatures, publication followed verification.
- [x] Release host - on Windows, `publish v0.6.4` (`6ddbf33`) logged `Verified 4 update signatures and matched all 8 GitHub draft files` before publication. The SHA-256 digests of all four published packages matched the local builds.

### Physical Menu key on macOS

**CHECKING**

- [x] Windows - in 0.6.5, pressing `Menu` with two marked files and the pointer over a third opened the configured Explorer or Itinavis menu without changing the selection. The address field opened its editing menu.
- [x] macOS 26.3.1 (Apple Silicon) - in the 0.6.5 debug build with accessibility active, **Esc** closed the menu after a right-click on the current marked file. Arrow keys moved the cursor and both files stayed marked.
- [x] macOS 26.3.1 - with two files marked and the pointer over a third, simulated `Menu` and **Shift+F10** opened the configured AppKit or Itinavis menu in 0.6.5. Both marks stayed intact. The local terminal opened its own menu.
- [ ] macOS - only the built-in keyboard was available. To check how AppKit handles the physical `Menu` key in 0.6.5, connect an external keyboard with that key. Focus one of two marked local files, hover over a third and press `Menu` with each menu setting. Check that the marks stay intact and the chosen menu opens. Focus the terminal and press `Menu` to open its own menu.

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

## Plans without a target version

### Terminal - standalone keymap editor

SSH profiles already support key bindings. Consider a separate Tools editor for changing default terminal bindings while preserving individual profile overrides.
