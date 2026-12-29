English | [Русский](USER_GUIDE.ru.md) | [简体中文](USER_GUIDE.zh.md)

# Itinavis user guide

[Itinavis](../README.md) · [Build from source](BUILD.md) · [Roadmap (Russian)](../ROADMAP.md)

## First run - copy a local file

Make a copy without changing the original. Start Itinavis with a local folder open. Choose a test file and a different writable folder that does not contain a file with the same name. The steps use the default shortcuts.

1. Open the folder containing the file.
2. Press **Ctrl+Shift+T** (**⌥⌘T** on Mac) to add a pane if you have only one.
3. Open the destination folder in the other pane.
4. Press **Tab** to return to the source.
5. Select the file.
6. Press **F5**.
7. Check the destination in the copy dialog.
8. Press **Enter**.

The file should appear in both panes with the same size. If the destination looks wrong, cancel with **Esc** before confirming.

## Tasks

- [Editor appearance and ligatures](#editor-appearance-and-ligatures) · [Find and replace text](#find-and-replace-text) · [Search terminal output](#search-terminal-output)
- [Pin a plugin section](#pin-a-plugin-section)
- [Drag a tab to split a pane](#move-a-tab-into-a-new-pane) · [Resize panes](#resize-four-panes) · [Switch between SSH and SFTP](#switch-between-ssh-and-sftp-in-the-same-folder) · [Quick preview over SFTP](#preview-files-over-sftp)
- [Four tabs in four panes](#turn-four-tabs-into-four-panes) · [Move a pane](#move-a-pane-with-all-its-tabs) · [Detach a tab and bring it back](#move-tabs-between-windows)
- [Copy a file to a server](#copy-a-file-to-a-server) · [Save an SSH profile](#save-an-ssh-profile) · [Open a server](#open-a-server-with-one-click)
- [Quick connect](#quick-connect) · [SSH keys and credentials](#manage-ssh-keys-and-credentials)
- [Run a command on several servers](#run-a-command-on-several-servers) · [Choose recipients](#choose-recipients) · [Use direct input](#use-direct-input) · [Return to one terminal](#return-to-one-terminal)
- [Find files](#search-for-files) · [Rename several files](#rename-several-files) · [Preview a file](#preview-a-file) · [Map disk usage](#map-disk-usage)
- [Open the project on GitHub](#open-the-project-on-github) · [Copy a local file](#first-run---copy-a-local-file)
- [Install on Windows](#install-on-windows) · [Update Itinavis](#update-itinavis)
- [Profiles, portable use and installation](#profiles-portable-use-and-installation) · [Set up the workspace](#set-up-the-workspace) · [Terminals, windows and analysis](#terminals-windows-and-analysis) · [Terminal input and scrolling](#terminal-input-and-scrolling)
- [Terminal profiles](#terminal-profiles) · [Terminal font and style](#terminal-font-and-style) · [Terminal encodings](#terminal-encodings) · [Terminal font size](#terminal-font-size) · [Why a terminal ended](#why-a-terminal-ended) · [Close confirmations](#close-confirmations)
- [File panes](#file-panes) · [Drive context menu](#drive-context-menu) · [Open the system trash](#open-the-system-trash)
- [Editing and comparison](#editing-and-comparison) · [Viewers and analysis](#viewers-and-analysis) · [Transfers](#transfers) · [Permanent deletion](#permanent-deletion)
- [Connect a storage service](#connect-a-storage-service) · [SSH profiles and bookmarks](#ssh-profiles-and-bookmarks) · [SSH agent and Git on Windows](#ssh-agent-and-git-on-windows) · [Port forwarding](#port-forwarding) · [SSH terminal](#ssh-terminal)
- [Credentials and migration](#credentials-and-migration) · [Application master password](#application-master-password) · [Transfer settings](#transfer-settings) · [Import settings](#import-settings)

[↑ Tasks](#tasks)

## Profiles, portable use and installation

The [plugin guide](../PLUGINS.md) covers installation, dependencies and the two SDKs. The core package includes local files and shells, search, transfers, editing and a text and hex viewer with syntax highlighting. The full package also includes network, viewer and tool modules in `plugins/`. In **Settings > Plugins**, review the loaded providers and enable or disable them for the next launch. Run `itinavis-cli plugins` to see the same information as JSON.

[↑ Tasks](#tasks)

### Install on Windows

1. Download the x64 MSI from [Itinavis releases](https://github.com/Vitalick/itinavis/releases). Save your work and close Itinavis. Open the MSI. For an existing installation, setup reuses the folder, scope, plugins and shortcuts automatically. A self-signed installer may appear as an unknown publisher.
2. On a new installation, select **Quick installation** for all included plugins and a Start menu shortcut, or **Custom installation** to choose components. Choose **English**, **Русский** or **简体中文** from the language list and use **Dark** or **Light** to change the theme. Click **Next**.
3. Choose **Just for me** (no administrator rights, `%LOCALAPPDATA%\Programs\Itinavis`) or **For all users** (administrator rights, `%ProgramFiles%\Itinavis`). Click **Next**. If Windows requests elevation, approve to return to the same selection and click **Next** again. Cancelling leaves the original wizard open.
4. For a custom installation, enter the folder or click **Browse…**. Select plugins. A dependency marked **(required)** stays selected while another plugin needs it. Set **Create a Start menu shortcut** and **Create a desktop shortcut** independently. Click **Next**.
5. Check the folder and components. If **Install Microsoft Visual C++ x64** appears, the required runtime is missing. Select it and click **Install**. Follow the Microsoft installer. This step requires internet access and may require administrator rights even for **Just for me**. If you skip it, install the [x64 runtime](https://aka.ms/vc14/vc_redist.x64.exe) before opening Itinavis.
6. Wait for Windows Installer to verify the MSI signature and security policy. The elapsed time keeps counting while Windows checks the package. Setup then checks free space, copies files and registers the installation. Starting with the 0.5.2 MSI, updates replace files in the existing folder and leave your shortcuts in place.
7. With the runtime installed, select **Launch Itinavis** to open the app when you click **Finish**. Leave it unchecked to close setup without starting the app.
8. In Itinavis, check **Settings > Plugins** and the selected shortcuts. To uninstall, use Windows **Installed apps**.

![Custom installation with separate Start menu and desktop shortcuts](images/installer-en.png)

*Choose Start menu and desktop shortcuts independently.*

[↑ Tasks](#tasks)

### Portable and Unix packages

- **Windows portable** - extract `portable.zip` to a writable folder and open `Itinavis.exe`. Keep both copies of `vcruntime140.dll` in place. No separate Visual C++ installation is required. Keep the adjacent `app` folder with the plugins and `itinavis-cli.exe`. The first launch creates a `data` folder. Keep it when updating.
- **macOS** - open the DMG and drag Itinavis from the left onto the **Applications** shortcut on the right. Check that Itinavis appears in `/Applications`, then eject the image. This build lacks Developer ID signing and Apple notarization. Find the CLI in `Itinavis.app/Contents/MacOS/`.
- **Linux** - allow execution in file properties or run `chmod +x Itinavis-*.AppImage`, then open the AppImage. Pass `--cli` for the command line. If FUSE is unavailable, pass `--appimage-extract-and-run` first.

The portable ZIP selects its own profile automatically. When running from an ordinary writable directory, `--portable` keeps data beside the application. Use `itinavis-ui --workspace "D:\Itinavis\Lab"` to select a separate directory. Both options also work in [Itinavis CLI](../crates/itinavis-cli/README.md). Custom workspaces keep their own SSH host trust file, settings, connections, bookmarks and viewer associations. External AWS profiles, rclone connections and SSH agents belong to the operating system.

On macOS, use **⌘T** and **⌘W** for tabs, **⌘N** for a new window, **⌥⌘W** to detach a tab, **⌘1** through **⌘0** to select a tab, **⌘F** for search, **Ctrl+Q** or **⌘Y** for quick view and **⌥⌘S** for servers. **⌘↑** opens the parent folder, **⌘[** goes back and **⌘]** goes forward. Press **⌘,** for settings, **⌘M** to minimize the window and **⌘Q** to quit Itinavis. You can cancel quitting if a window has unsaved edits, live sessions or active transfers. In the terminal, **⌘C** copies a selection and **⌘V** pastes. Control sequences such as **⌃C** and Tab go to the shell.

[↑ Tasks](#tasks)

### Open the project on GitHub

To find the installed version and visit the project, start Itinavis with a browser available.

1. Open **Help > About Itinavis** (**Itinavis > About Itinavis** on macOS).
2. Click **Repository on GitHub** below the version.

Your browser opens [Vitalick/itinavis](https://github.com/Vitalick/itinavis). The link is available even during an update check.

![About Itinavis with the GitHub link and update button](images/update-check-en.png)

*The GitHub link is above the divider. **Check for updates** is below it.*

[↑ Tasks](#tasks)

### Update Itinavis

Use an installed MSI, an extracted portable ZIP, a writable AppImage or an installed Apple Silicon app. Connect to the internet. By default, Itinavis checks for stable releases at startup and every four hours. Checks pause during confirmation, download and while the installation result is visible. **Dismiss** closes the message without starting a check.

1. For manual checks only, open **All settings… > General**, clear **Automatically check for updates** and click **Apply**.
2. Choose **Check for updates** from the menu. **About Itinavis** opens without contacting either source. Click **Check for updates** in the dialog to see progress. The setting survives a restart.

[↑ Tasks](#tasks)

### Portable profiles on Mac

The default profile is already outside the app. These steps apply only if you use `--portable`.

1. Quit other copies of Itinavis. In a writable folder, launch `Itinavis.app/Contents/MacOS/itinavis-ui --portable`. The app and CLI share `Itinavis Data` next to `Itinavis.app`. Keep that folder when moving the app.
2. If the old profile is still in `Contents/MacOS/data`, the first portable launch makes and verifies a backup in `Itinavis Backup-…/data` beside the app, then moves the original profile to `Itinavis Data`. Check your tabs and **Settings > Plugins** before updating. To restore a backup, quit the app, rename the current data folder and copy the backed-up `data` folder to `Itinavis Data`.
3. If both profiles exist or the backup fails, Itinavis keeps the embedded profile and pauses updates. Quit the app, move the other folder aside or check write access and disk space, then retry. Before replacing an older app manually in Finder, use **Show Package Contents** and move any embedded profile outside the app first. For a custom profile, select its new location with `--workspace`.

[↑ Tasks](#tasks)

### To check for and install an update

1. On Windows and Linux, choose **Help > Check for updates**. On macOS, choose **Itinavis > Check for updates**. **About Itinavis** shows the installed version and progress for each source. To fetch the release list again, click **Check for updates** in this dialog. If you have the latest version, it says **No updates available.**

   The next steps show a test update from 0.5.0 to 0.5.1.

2. Click **Update to 0.5.1** next to Search or in **About Itinavis**. Review **What’s new in 0.5.1**. You can scroll and copy the text. GitHub provides the full description in all languages included by the author. The alternative source provides notes in your interface language, with English as a fallback. If the release has no notes, the dialog says so.
3. Choose **Cancel** to return without downloading the package. When ready, save your work, finish transfers and close active sessions. Choose **Install and restart** to download the package. After the download, look for **Verifying package signature…** at the top of the window. For an all-users installation, Windows may ask for administrator approval. When updating from 0.5.3 or later, approve the installer prompt to proceed. If you decline, the current version reopens. You can start Itinavis with normal privileges.
4. After the automatic restart, look for **Itinavis was updated to 0.5.1.** The app checks the running version before showing this message. Choose **Dismiss**. Verify the version in **About Itinavis** and your selection in **Settings > Plugins**. The installation location and profile stay the same.

![Release notes and the choice to cancel or install and restart](images/update-en.png)

*Check the target version before restarting.*

Itinavis compares stable `vX.Y.Z` versions across release branches. Drafts, Preview builds and release candidates are excluded.

The app checks GitHub and the **Alternative source** in parallel. Each connection has a two-second timeout. Signature checks and downloads can take longer. If a source lists the installed version or an older one, the app skips the package check. It picks the newest verified version for your installation. If both have that version, the alternative source takes priority. If either source is unavailable, the other can still provide the update. Until you confirm installation, Itinavis requests only metadata and signatures. For a newer release it checks the package signature for your OS and architecture. The installer downloads after confirmation.

- If automatic installation is unavailable, **Update to 0.5.1** opens an explanation. Choose **Open release** to read the instructions for your platform on GitHub, or close the dialog to keep your current version.
- If the check fails, choose **Check for updates** again or **GitHub releases**. If the download fails, **Open release** takes you to the selected version on GitHub. If the app could not confirm that page, **GitHub releases** opens the full list.
- If verification fails, the current installation stays in place. Do not run the downloaded file. Check for updates again later.
- If Windows Installer reports “Invalid command line argument” when updating from 0.5.0 or 0.5.1, save your work and close Itinavis. Download the new x64 MSI from [Itinavis releases](https://github.com/Vitalick/itinavis/releases) and [open it directly](#install-on-windows). Leave the current version installed. Launch Itinavis from your usual shortcut and check **Help > About Itinavis**.

[↑ Tasks](#tasks)

## Connect a storage service

### Open an S3 prefix

Open a bucket as a file pane. You need the S3 plugin, the signing region, the service address and permission to list the prefix.

1. Press **Ctrl+N** (**⌥⌘S** on Mac).
2. Click **+** in the server list.
3. Choose **S3**.
4. Enter `s3://example-archive/reports/2026/` or specify the bucket and prefix separately.
5. Set the signing region, for example `eu-central-1`.
6. Leave the endpoint empty for AWS or enter your provider's trusted HTTPS endpoint.
7. Choose environment credentials, a named credentials file profile, temporary keys with an optional session token, or public read-only access.
8. Check the endpoint before sending signed requests.
9. Click **Test connection**.
10. Open the connection in a tab.

The prefix should appear as a directory. If listing all buckets is forbidden, name the bucket directly. Some providers require path-style addressing.

[↑ Tasks](#tasks)

### Copy and inspect S3 objects

Use **F5** for transfers. On S3, prefixes act as directories. A move can copy, verify and then delete. This sequence can leave both objects after interruption. Provider support for conditional writes, history, tags and restore varies. Select a file and open the versions command to inspect available revisions.

A server-side S3 copy needs permission to read source tags and complete a multipart upload. The destination condition is checked on completion, including for a small object. If a service ignores conditional DELETE, another client can change an object between the last check and removal. For shared buckets, enable versioning and check the copy before deleting the original.

[↑ Tasks](#tasks)

### Other storage services

For WebDAV enter an HTTPS collection URL. For a single HTTP resource enter the direct HTTPS link. FTP and FTPS open for reading. Use `ftps://` for explicit TLS or `ftpsi://` for implicit TLS. Plain FTP exposes passwords and contents on the network. For other storage types choose a preconfigured rclone remote. Its panel is read only and requires a separate rclone installation.

[↑ Tasks](#tasks)

## Editing and comparison

1. Select a text file and press **F4**. With the viewer enabled, use **Preview** and **Edit** on the left of the toolbar to switch views without saving. The button for the active mode stays pressed.
2. Hover over the icons for command names and shortcuts. Narrow the pane and open **More** (the three dots) for actions that no longer fit. If **Wrap lines** is off, enable it there or on the toolbar.
3. Widen the pane. Check that **Wrap lines** stays pressed and the draft is unchanged. Use **Undo** or **Redo** to review edits and **Find** to search the text.

**Wrap lines** changes how both comparison panes display long lines.

**F4** opens the editor in the preview pane. You can also select **Edit** in F3 and switch back to preview an unsaved draft with syntax highlighting. Editing always loads the full document. The editor accepts UTF-8 and BOM-marked UTF-16 files up to 4 MiB and 50,000 lines. **Ctrl+S** requests confirmation before saving. **Save as** creates a sibling without overwriting an existing file. **Original** and **On storage** show a second pane and the first differing line. If the stored file changed, compare it and save a separate copy. Use the Files menu to create a blank document or open a local file in an external editor.

Use **Compare folders** with two open file panes. Review the proposed actions before applying them. The [CLI manual](../crates/itinavis-cli/README.md) covers scheduled jobs, monitoring, synchronization plans and multi-root analysis. In **Tools**, open **SQLite query** to choose a local database, run a read-only query with Ctrl+Enter and cancel it if necessary.

[↑ Tasks](#tasks)

### Editor appearance and ligatures

Choose an installed monospace font with programming ligatures, such as Cascadia Code. If the selected face combines none of the tested operators, the **Ligatures** checkbox is clear and disabled. Switching back to a supported face restores your previous setting.

| Ligatures off | Ligatures on |
| --- | --- |
| ![Separate operators](images/ligatures-off.png) | ![Joined operators](images/ligatures-on.png) |

1. Open **Settings > Text editor**. Choose a font, **Font size**, **Weight**, **Italic** and **Line spacing, %**. Change the text, background, selection and syntax colors. The sample updates without editing your file.
2. Toggle **Ligatures** and compare `->`, `!=` and `===`. **Reset section** restores the defaults. Choose **Apply** to save or **Cancel** to discard changes since the last save.
3. To choose independently for other modes, open **Settings > Viewer > Text viewer font** or the [terminal font controls](#terminal-font-and-style). Choose a family and toggle **Ligatures** there.
4. Reopen a text file. Search for `!=` and copy just the `!`. Both operations use the original characters. In a terminal, the text after the pair stays in the same column.

![Text editor settings and live code sample](images/editor-appearance-en.png)

### Find and replace text

**Find text in Preview**

1. Open a text file with **F3** or type `item42` in a draft and choose **Preview** without saving.
2. Click **Find** on the preview toolbar, click the magnifying glass at the top right or press **Ctrl+F** (**⌘F** on Mac). Enable **Regular expression** and enter `item[0-9]+`.
3. Check that `item42` is highlighted and the match number appears beside the query. Use **F3** and **Shift+F3** to navigate. Tables and trees show the visible data as text during search. Click either magnifying glass to close search. The file stays unchanged.

**Replace text in the editor**

Open an editable text file with **F4**. Use **Find** and **Replace** on the toolbar or under **More** to switch modes without losing the query or options. Click the active button again to close both rows. To try the example, use a draft containing `Smith, Ana`.

1. Select the part to search, or leave the selection empty for the entire file. Choose **Edit > Find** (**Ctrl+F**, **⌘F** on Mac). To open the replacement row, click the arrow on the left or choose **Edit > Replace** (**Ctrl+R**, **⌘R** on Mac). Replacement is available only in a writable editor.
2. If you selected text, open **Filter search results** and enable **Search in selection** to keep the original boundaries while navigating. For recognized languages the menu also offers **Anywhere**, **In comments**, **In string literals**, **Except comments**, **Except string literals** or **Except comments and string literals**.
3. Use **Match case**, **Whole words** or **Insert newline** as needed. For the example, enable **Regular expression** and enter `(\w+), (\w+)`.
4. Enter `$2 $1` in **Replacement text**. The preview next to `Smith, Ana` shows `Ana Smith`. The document stays unchanged. Press **F3** for the next match or **Shift+F3** for the previous one. In the search field, **Enter** and **Shift+Enter** also work. The preview appears only for replacements that reference a capture group.
5. Check the number on **Replace all**. It counts only matches that will change. Choose **Exclude this match** to skip a result or **Include this match** to restore it.
6. Choose **Replace** or **Replace all**. Check that the name reads `Ana Smith`. Close search with **Esc** and use **Undo** to restore the previous text in one step.

![The preview shows Ana Smith next to the first match. Replace all shows four changes.](images/search-editor-en.png)

Plain text mode inserts `$1` literally. Leave the replacement empty to delete matches. Use **Insert newline** to split the replacement across lines and **Preserve case** to follow the capitalization of each match.

[↑ Tasks](#tasks)

## Credentials and migration

For a jump host, select an active SSH tab and open the server list. Click **+** or right-click a saved server and choose **Edit profile**. In the account settings for the next connection, check **Use this SSH connection as a jump host for this login**. Itinavis verifies each server separately. The route applies to this login only.

Use **Choose key file** in a profile or the **Connect** dialog (`Alt+Shift+Q`) to browse for a private SSH key. You can also use a password, a key agent or server prompts. Check the endpoint and fingerprint before answering a challenge. For a saved password or manual access keys, explicitly choose the master password vault or your system store. The vault is bound to the profile and endpoint. Unlock it when needed, clear fields to lock, and use **Forget** before deleting a profile. Back up encrypted files with their profile. A lost master password cannot be recovered.

To migrate a previous profile tree, open **View > Settings > Import settings** and choose **Import sessions.toml…**, select a copy of `sessions.toml`, review the addresses and choose profiles. Conflicting and unsupported entries are skipped. The importer leaves keys, commands and passwords behind. Imported S3 profiles require manual credentials and start read only. Undo is available until the imported catalog changes.

[↑ Tasks](#tasks)

## Terminals, windows and analysis

### Open a local terminal

Run a local shell in the current folder. You need a file pane and an installed shell.

1. Open a local folder.
2. Press **Ctrl+Alt+P**.
3. Choose an installed shell.
4. Run a command that prints the working directory, such as `Get-Location` in PowerShell or `pwd` in Bash.

Check that the result matches the folder.

Windows options include PowerShell, CMD and WSL when installed. Unix supports local PTYs. Xterm, Xterm-256color, VT100, VT220, Linux and ANSI are terminal profiles. Compatibility depends on the remote application. Direct Telnet over TLS, Telnet, raw TCP, serial ports and local pipes or sockets are separate connection types. Choose encrypted transports for sensitive work.

[↑ Tasks](#tasks)

### Search terminal output

1. Open a local or SSH terminal with output to search. You can select text before opening the search bar or while it is open.
2. Choose **Edit > Find** or press **Ctrl+Shift+F** (**⌘F** on Mac). The magnifying glasses in the terminal header and at the top right and **Find in terminal history** in the context menu open the same search.
3. Type a word such as `warning`. **Filter search results** switches between **All output** and **Search in selection**. **Insert newline** works in plain text and **Regular expression** modes.
4. The counter shows the current match and total. Use ↓ or **F3** for the next match and ↑ or **Shift+F3** for the previous one. Only matches entirely inside the selection count when the filter is on. Switch to **All output** to include scrollback. **Enter** and **Shift+Enter** in the search field and the terminal shortcuts **Ctrl+F3** and **Ctrl+Shift+F3** still work. With **0 results**, the arrows are disabled. An invalid expression shows a separate error.
5. Press **Esc**. The terminal has focus again and the command you were typing is unchanged.

![The second of two warnings in the active terminal](images/search-terminal-en.png)

[↑ Tasks](#tasks)

### Move between windows and lock a terminal

The main window remembers its display, position, size and maximized or full-screen state independently of tab restoration. If that display is disconnected, the window opens on an available display. On macOS, the system menu bar shows commands for the active Itinavis window. The title bar keeps the action buttons on the right. In full screen, move the pointer to the top of the display to reveal the macOS window controls. On Windows and Linux, the menus stay in the window.

**Ctrl+Alt+N** opens an empty window ready to receive tabs. On startup, session restore skips empty windows when at least one window has tabs. If all windows were empty, it restores just one. **Ctrl+Alt+W** moves a tab to a new window. **Alt+1** through **Alt+0** select a tab. **Ctrl+Alt+K** locks terminal input and display. **Ctrl+Shift+M** shows the recipients in the command bar. Check each recipient before sending. **Ctrl+Shift+F** (**⌘F** on Mac) searches terminal history. **Ctrl+R** goes to the shell. Logging is optional and may capture private data. Named layouts restore connections as inactive tabs for manual review. Moving the last tab to another window closes the source window after checking for unsaved work.

[↑ Tasks](#tasks)

### Prepare a draft

The command bar sits above the function keys. Press **Shift+Enter** (**⇧↩** on Mac) or click the return arrow to add a line to the draft. The field grows up to five lines, then scrolls.

In a local folder it uses that folder as the working directory. In a connected SFTP folder, **Enter** places the command in the linked SSH terminal's draft for review. It leaves any existing terminal draft intact.

In a terminal, the selected send key (**Enter** by default) sends the draft to the checked recipients without a confirmation prompt. Underlined titles mark recipients. On compact tabs the colored dot shows status. Green means ready, yellow means waiting, red indicates an error or disconnection and blue indicates unread output.

[↑ Tasks](#tasks)

### Run a command on several servers

Get each server's name with a single command. You need two connected SSH terminals, the command bar visible and **Direct input · off**. For this example [open a terminal](#open-a-server-with-one-click) in each of two panes. Leave only these two terminals visible. Both hosts must support `hostname`.

1. Click **Recipients** to the left of the command field or press **Ctrl+Shift+M** (**⇧⌘M** on Mac).
2. Click **Visible**.
3. Check that the **2 terminals** list contains exactly the intended hosts.
4. Under **Send with**, choose **Enter**.
5. Under **Delivery order**, choose **All at once**.

![Recipients button and picker with Web and Build checked in different panes](images/recipients-en.png)

*The lower left button opens this list. Each pane has one checked terminal. **Visible** stays pressed.*

6. Press **Esc** to close the picker.
7. Type `hostname` in the shared command field.
8. Check the underlines on the destination tabs before sending.
9. Press **Enter**.

![SSH terminals with independent hostname output and the shared input below](images/hostname-en.png)

*Web reports `web-01` on the left. Build reports `build-02` on the right. The draft clears after sending.*

[↑ Tasks](#tasks)

### Choose recipients

1. Open two connected terminals in one pane and another in a second pane. In **Recipients**, choose **Visible**.
2. Switch tabs in the first pane. Check that the underline moves to the new terminal and stays in the second pane. **Visible** stays pressed for commands and direct input. It skips file tabs, hidden panes, locked terminals and disconnected sessions.
3. Choose **Clear all** and switch tabs again. The selection stays empty. Checking a terminal or pane, **Select all** and **Send commands here** also switch to manual selection. Choose **Active** to follow only the focused terminal again.

To check background output, leave a command running, switch to another tab in the same pane and hover over the first tab. The thumbnail updates without moving focus, changing recipients or clearing unread output. The active tab in each pane and locked terminals show only the text tooltip.

To choose specific sessions in one pane, start with connected terminals. You can leave a command in the draft.

1. Select the tabs with **Ctrl** (**⌘** on Mac) or a range with **Shift**.
2. Right-click a selected tab.
3. Choose **Send commands here**.

Check the underlines. Merely highlighting tabs leaves recipients unchanged. The menu command preserves an unsent draft and leaves paused input paused.

| To select | Action |
| --- | --- |
| Individual terminals across panes | Open **Recipients** and check the names. The first manual check replaces **Active**. |
| A pane | Check the pane in the picker or right-click its number and choose **Send commands here**. Use **Clear all** first to exclude other panes. |
| Every available terminal in the window | Click **Select all**. File tabs, locked and disconnected terminals are skipped. |
| No terminals | Click **Clear all**. |

Right-clicking the terminal command bar also opens the picker. Each pane shows the selected count. A dash means some terminals are selected. Collapse a pane with its arrow or hover over a shortened name to see it in full. Drag a numbered handle to another pane's center to swap them. The same terminals stay checked. Panes are numbered by row, starting at 1 in each window. **F3** keeps those numbers even when the preview covers other panes.

**Send with** offers **Enter** and **Ctrl+Enter** (**↩** and **⌘↩** on Mac). **One at a time · 150 ms** spaces out complete commands. The order is saved across restarts. Changing the send key, delay or input mode keeps the same recipients.

[↑ Tasks](#tasks)

### Use direct input

Send each keystroke to the checked terminals. Check the recipients and start with an empty draft. **Enabling direct input sends any existing draft immediately, without Enter.**

1. Click **Direct input · off**.
2. Check for **Direct input · on**, a caret in the shared field and keyboard icons on wide recipient tabs.
3. Type `hostname` without pressing **Enter**.

![Direct input with a caret and keyboard icons on both underlined tabs](images/direct-en.png)

*When the shared field has focus, both marked shells receive the characters. The field stays empty.*

4. Click inside one terminal.

![Direct input paused with both recipients retained](images/paused-en.png)

*The label **Direct input · paused** means only the focused terminal receives your typing. The recipient count stays at two.*

5. Click the shared field to resume direct input.
6. Press **Enter** to run the example on both hosts.
7. Press **Esc** in the shared field to leave direct input.

Check for **Direct input · off**. The checks remain. Leaving direct input cannot recall text already sent to a shell.

[↑ Tasks](#tasks)

### Return to one terminal

To make the shared bar follow a single terminal again, start with direct input off.

1. Activate the desired terminal.
2. Open **Recipients**.
3. Click **Active**.

![Active pressed and only Build checked](images/active-en.png)

*Only Build is checked. Switch to Web and verify that the underline moves to Web.*

[↑ Tasks](#tasks)

### Use the bar in file tabs

With the command bar visible, open a local folder and a terminal in separate tabs.

1. In the terminal, choose **Recipients** and leave a draft in the field.
2. Switch to the folder. Click the path or right-click the bar. **Copy path** copies the current path. Choose **Open terminal here** to start a shell or **Switch to the linked terminal** if one is already open. The menu also offers **Choose shell and layout** and **Clear command history for this tab**.
3. Enter a command in the file tab. It runs in that folder. Return to the terminal and check that the draft and recipients are unchanged.

Use **Ctrl+Shift+M** (**⇧⌘M** on Mac) to open the recipient picker from a file tab. The bar stays in place on tabs that cannot execute commands. Double-click a splitter to equalize the two adjacent panes.

In the SFTP header, **SSH** opens the linked terminal or switches to it without changing its folder. **cd** asks you to confirm a directory change in the terminal. The shield button controls [sudo access](#request-sudo-in-sftp). To open an independent shell, click the ellipsis on the command bar and choose **New terminal on this connection**.

[↑ Tasks](#tasks)

### Inspect folder sizes

Open detailed analysis from a folder preview. A new tab beside the folder shows a live breakdown above the size map. Drag the divider to resize them. While scanning, each percentage is a share of the bytes counted so far. Use the search button on a size map to filter the snapshot by name, path, extension, size or UTC date. Selecting a result locates it on the map. **Show in folder** checks the live location before moving the file cursor.

The **Disk usage** tab moves the largest items to the top as sizes change. Hover over a row to pause sorting. A yellow pause indicator stays visible until you leave the rows. Counting continues. Map tooltips show a readable size and the exact byte count with grouped digits.

To refresh part of a **Disk usage** report, keep the source tab open.

1. Press **Ctrl+Shift+S** and choose the current folder. Wait for the map to appear.
2. Check folders in the list or use **Space**. Double-click to enter a folder and use **Backspace** to return. Checks persist across levels.
3. Right-click a checked folder and choose **Rescan selected folders**. For one folder, right-click it directly.
4. Check the new sizes and counts in the list and the map. Parent totals update, other branches keep their previous values and the current folder stays open. Use **Recalculate** for a full scan.

The built-in scanner counts each local directory once per scan on macOS and Linux. For example, when scanning `/` on APFS, `/Users` and `/System/Volumes/Data/Users` can point to the same directory. Folders found only on the Data volume still contribute to the total.

Under **Settings > Plugins > Disk usage**, choose the thread count for new local scans and parallel SFTP listings. The default is four. External analyzers and server commands manage their own concurrency.

For an SFTP folder total, Itinavis runs GNU `du` over the existing SSH connection. GNU `find` passes it regular files in batches. A detailed map needs paths and timestamps, so it uses `find` directly. This also supplies totals when `du` fails. Itinavis checks the top level against SFTP to make sure both services see the same folder. If it has to list subfolders over SFTP, the status shows why, for example insufficient permissions, unsupported command options or a mismatch between SSH and SFTP. All methods count logical file sizes and skip symbolic links.

When you enter a remote folder, its path appears immediately. A spinner replaces the previous listing until the folder opens. Press **Esc** to return to the last folder, or **Retry** if the initial request was cancelled. Continuing to navigate prevents old responses from replacing the new listing.

Install `viewer-table` to filter and sort CSV, TSV and JSON Lines in formatted view. In formatted Markdown, table columns follow the alignment in the source. Wide tables scroll horizontally and repeat their header after filtering or paging. Click a row to jump to the source. Markdown plugin settings can start on the outline and show line numbers.

[↑ Tasks](#tasks)

### Terminal profiles

Open **Settings**. Under **Application**, choose **Terminal > Terminal profiles**.

1. Select **Match the application** on the left to have the terminal background and text follow the window theme. For a fixed palette, select **Basic**, **Ocean** or another profile. The preview shows a selected file, different text styles, all 16 ANSI colors and the cursor. In a narrow window click **Choose profile…** to see the list.
2. On **Colors**, set the background color and opacity. **Choose image…** adds a local PNG, JPEG or WebP file with its own opacity. Keep it in place. If it is unavailable the background color remains visible. **Solid Colors** includes a removable pink backdrop over a white fill.
3. Edit the text, bold and selection swatches and both ANSI rows. **Adjust text contrast automatically** helps keep foreground colors legible. Open **Font** to change the typeface, size, weight, text styles, smoothing and spacing. On macOS **System fonts…** opens the system font panel. Choose a fixed-width family. Open **Cursor** for the shape, color and blinking.
4. To keep a copy, click **+** or **••• > Duplicate profile**, enter a name below the list and click **Save**. You can edit any profile, including a built-in one. Click **−** to remove the selected profile. **••• > Default profiles** restores the original list and clears custom profiles and edits. Export copies you want to keep first. Click **Cancel** to discard changes before applying.
5. To make this selection the default, click **Set as default**. Click **OK** in Settings. Reopen the editor to check the default and open a new terminal to check the result.

![Terminal profiles with the preview, background, text and ANSI colors](images/terminal-profiles-en.png)

*The preview reflects the background and ANSI colors of the selected profile.*

Use **••• > Export…** to save the current design as an Itinavis JSON file. On another computer choose **••• > Import…**, select the file and give the copy a unique name. Images and fonts are not embedded. On macOS **Copy with formatting** adds text styles and colors for applications that accept HTML. Plain text remains available.

To style one SSH connection, open its **Profile** tab, choose **Terminal profiles**, edit and click **Apply**, then **Save**. **Inherit appearance** clears this connection’s overrides. Use **Individual overrides** for a single field or a saved color scheme. The same controls in **Default settings** apply to servers that inherit their appearance. Compare two connections to verify which one changed.

[↑ Tasks](#tasks)

### Terminal font and style

Install any additional fixed-width fonts on this computer before opening the profile.

1. In **Settings**, choose **Application > Terminal > Terminal profiles > Font**. You can also type `Font` in **Find a setting**. Clear the query to see all sections again. **Terminal** stays selected under **Application**.
2. Under **Terminal font**, open the list. Type part of a name in **Search fonts**. Each row shows `0O 1Il Aa {} ->` in that font. The checkmark identifies the current choice. If nothing matches, clear the search. Press **Esc** to close the list without changing the font.
3. Choose a family or **System monospace** and check the preview. On macOS, **System fonts…** also opens the system font panel. Set **Weight** and [**Font size**](#terminal-font-size) separately.
4. Under **Style**, combine **Italic**, **Underline** and **Strikethrough**. Each enabled button has a checkmark. Use **Smooth text** independently and adjust character and line spacing under **Spacing**. Toggle **Ligatures** to compare the examples in the selected font. If the checkbox is disabled, choose a font with programming ligatures. Toggling the checkbox keeps the selected font.
5. Click **OK** and reopen the profile to verify the font and styles. To discard changes made since the last **Apply**, click **Cancel** instead.

![Installed fonts with a search field and a sample in each family](images/font-picker-en.png)

*Compare the same sample across the installed families.*

[↑ Tasks](#tasks)

### Terminal encodings

Check the character encoding used by the shell or device. A new profile starts with UTF-8.

1. Open **Settings > Application > Terminal > Encodings**. Check the entries you need, for example **Windows-1251**. **Enable all**, **Disable all** and **Restore defaults** change the menu list. UTF-8 and the current choice stay accessible.
2. Under **Terminal profiles** use the encoding menu beside **Cursor**. Click **OK**. To save an independent choice for SSH, use the same menu in the connection’s **Terminal profiles**, then click **Apply** and **Save**.
3. To change only the active tab, right-click the terminal and open **Encodings**. Check newly printed text and type a few familiar characters. Existing output stays unchanged. If a character cannot be represented, the terminal rejects that input. Recording and hex inspection preserve the original bytes.

![Selecting encodings for the terminal menu](images/terminal-encodings-en.png)

*Checked encodings appear in the terminal menu.*

[↑ Tasks](#tasks)

### Terminal font size

Start a local terminal and, if available, open an SSH terminal alongside it.

1. In **Settings > Application > Terminal > Terminal profiles**, click **Font** and set **Font size**. Enter 8 to 96 pixels or use the plus and minus buttons. Check the preview and click **OK**. On macOS, **Restore default** and the first launch use the font size of the default system terminal profile when available. Otherwise the default is 14 pixels. Previously saved sizes remain in effect until changed.
2. Compare the open terminals. The size changes without reconnecting and persists across restarts. An explicit size in the SSH profile takes priority over the server list defaults. Both take priority over the application setting.
3. Right-click the terminal or press **Menu** while it has focus to see the current font size and its source. Use **Increase font size** or **Decrease font size**. Only this tab changes. **Reset font size** restores the latest configured size.
4. On a Mac or a Windows PC with a compatible trackpad, point at the terminal. Spread two fingers to enlarge the text or pinch them together to reduce it. No modifier key is needed. Right-click inside the terminal to check the size.

![Font size set to 16 pixels with Italic enabled and spacing controls below](images/font-en.png)

*The sample uses Cascadia Code at 16 px with **Italic** and **Ligatures** enabled. Adjust the spacing below.*

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| Increase | `Ctrl++` or `Ctrl+=` | `⌘+` or `⌘=` |
| Decrease | `Ctrl+-` | `⌘-` |
| Reset | `Ctrl+0` | `⌘⇧0` |
| Wheel or trackpad | Hold **Ctrl** and scroll | Hold **⌘** and scroll |

After a long listing such as `history` in Zsh, decrease the font size to see earlier lines above the prompt. Long lines wrap when you increase the size and rejoin when you reset it. If you are reading scrollback, the terminal keeps your place. The shortcuts send no input to the shell. On macOS **⌘0** still selects a tab.

[↑ Tasks](#tasks)

### Why a terminal ended

Use a spare shell with no work in progress.

1. Run `echo final-output` and then `exit 0`. Check that the last output and **Shell exited normally · Exit code 0** remain in the tab.
2. In another terminal run `exit 7`. Check for **Shell exited with an error · Exit code 7**. If the shell was stopped by a signal, the terminal shows the signal name when available.
3. If SSH stops responding, leave the tab open. By default Itinavis probes an idle connection every 30 seconds and allows six unanswered probes. A reply clears the counter and the same shell continues. If the connection ends, check the reason under the last output. The message distinguishes a closed channel, a server disconnect, a network error, a timeout and a plugin failure. If the cause is unknown, check the last event.
4. In a connected SSH tab using a saved profile, press **Ctrl+D** at an empty shell prompt. Wait for the session to end and for **Press Enter to reconnect.** Press **Enter** in the terminal. Check that the shell prompt returns in the same tab. Verify the host key and sign in again if asked. A one-time connection opens the connection dialog.

**Save an SSH disconnect report**

1. After an unexpected disconnect, click **Details** in the tab to check the last reply, missed probes and any recovery. **View log** highlights the disconnect. To save the preceding 10 minutes of SSH events, click **Save log…** under the disconnect message, check the preview and choose a file. Terminal recording can stay off.
2. After reconnecting or restarting, open **Help > Diagnostic report** and select an entry under **Recent SSH disconnects**. **Open logs folder** reveals the file. **Compare recent disconnects** puts multiple sessions on a single UTC timeline.
3. Check the anonymous session numbers and error codes, then click **Save report…** and choose a file. Open it to verify the preview. Commands, output, credentials, addresses, paths and free-form error messages are excluded. Nothing is sent automatically.

An active connection keeps at most 48 events from the last 10 minutes in memory. Itinavis saves a log only after an unexpected disconnect and adds the reconnection result. It removes logs after 24 hours, or sooner if they exceed 64 files or 512 KiB in total, oldest first. Copies you export remain yours. Reconnecting keeps the previous text in scrollback without resending commands.

![SSH report preview with a highlighted timeout and a successful reconnection](images/ssh-log-en.png)

*In this example, the server profile allows two missed replies. The next line shows when the new connection succeeded.*

[↑ Tasks](#tasks)

### Close confirmations

Open two Itinavis windows with active sessions to check the difference between closing a window and quitting.

1. Open **Settings > Tabs and shortcuts**. In **Confirmations**, choose **Confirm closing a tab**, **Confirm closing a window** and **Confirm quitting the application** independently. **Confirm running a saved command in multiple terminals** controls the separate prompt for saved commands. All prompts are on by default.
2. Clear **Confirm closing a window** and click **OK**. Closing one of the two windows no longer prompts about sessions. Closing the last window or choosing **Quit Itinavis** still prompts once for the application.
3. Tick **Don't ask again** and press **Esc**. The session stays open and focus returns to the previous control. Repeat to see the same prompt. Confirming with the box ticked saves just that choice across restarts. Turn the option back on in settings to restore the prompt.

![Closing and multi-terminal command confirmations](images/confirm-en.png)

*Review the prompts for closing sessions and running saved commands separately.*

Closing several tabs has its own confirmation. Pinned tabs and locked terminals retain their protections. Itinavis still warns about unsaved edits and unfinished transfers.

[↑ Tasks](#tasks)

### Terminal input and scrolling

Click inside a local or SSH terminal to type directly at the shell prompt.

If your shell offers inline history suggestions, try the following in either terminal theme.

1. Run `echo itinavis-history`, then type just `echo itin`.
2. With PowerShell and PSReadLine in **InlineView**, look for a muted gray `avis-history`. Other shells can choose their own suggestion colors.
3. Press **Right** at the end of the line to accept the suggestion or **Ctrl+C** to cancel. Check that the next command uses normal highlighting.

On macOS, **Option+←** and **Option+→** move by word. The shell decides where each word starts and ends. **Command+←** and **Command+→** send the same commands as **Ctrl+A** and **Ctrl+E**.

1. Type `echo one two three` without pressing **Enter**. Start inside `two` for each shortcut.
2. Press **Option+←** to move to the start of `two`. With default bindings, **Option+→** moves to the start of `three` in zsh and the end of `two` in Bash.
3. Use **Command+←** and **Command+→** to move to the start and end of the line. Check that the text stays intact. Press **Ctrl+C** to cancel.

To adjust how quickly you scroll through previous output, use a terminal with scrollback enabled.

1. Run `seq 1 200` on macOS or Linux, or `1..200` in PowerShell. Wait for the prompt and scroll up with the wheel or trackpad.
2. Open **Settings > Application > Terminal > Scrolling and sound**. Under **Scrollback speed**, select **Manual**. Drag the slider or focus it and use the arrow keys to adjust the value in steps of 1%. The number beside it shows the speed as a percentage of the system speed, from 10% to 300%.
3. Set 50% and click **OK**. Repeat the same movement from the same line. In open terminals the view should move half as far, with the same history limit. Select **System** and click **OK** to restore the original speed.

Programs that handle mouse input receive wheel events directly. On the alternate screen, programs with mouse input off receive **↑** or **↓** instead. Back at the prompt, scrolling moves through history without changing the command.

[↑ Tasks](#tasks)

## Set up the workspace

Itinavis generates a subtle gradient for the entire window at startup. The pattern adapts to window size and display scale and stays in place during navigation and pane resizing. You can override the file list background. The selected tab rises and brightens. A thin violet line marks the current tab in the focused pane. By default, tabs share the available width equally. Unavailable commands on the bottom bar have muted labels. Hover to see what the command needs.

[↑ Tasks](#tasks)

### Switch drives

Drive tiles keep their order when you switch drives. The closed drive selector shows an icon and a short identifier such as `C` on Windows, `disk4s1` on macOS or `/sda1` on Linux. On macOS, the open list and tooltip pair the identifier with the volume name and mount path, for example `disk4s1 Untitled · /Volumes/Untitled` or `disk3s3s1 Macintosh HD · /`. If the device is unknown, it uses the last part of the mount path. Remote shortcuts show `/`. The space indicator shows only the free and total capacity. Open the list to see full names. The root folder button takes you to the top of the drive. The up arrow goes up one level. Click a parent folder in the path to open it or click the current folder to edit the path.

A new profile starts with one local folder. Windows places the address bar above a separate row of commands. On Linux, **Places** puts the path and actions on one line next to a sidebar with system folders and mounted volumes. On macOS, the path is below the listing. Choose **View > File browser style** to change the current tab. **Set default appearance** changes the default for file panes. Choose **Use default** to remove a tab override. The style and the way files are arranged are independent.

[↑ Tasks](#tasks)

### Choose file icons

Open **Settings > File panes > Icons** to choose system icons (the default), icons by file type, a standard set or hidden icons. The selection checkmark stays visible in every mode. Adjust list and tile sizes separately. The preview shows the size in pixels at the current display scale. You can turn markers for shortcuts, hidden items and system files on or off.

In system mode, choose whether to read individual program and shortcut icons on each kind of drive. This is enabled on local drives by default. Network and removable drives use type icons unless you opt in. SFTP and cloud panes use file extensions without downloading files. Refresh the folder to reload changed file associations immediately. Otherwise the cache rechecks them on the next redraw after a minute.

With **All panes** selected, enter extensions such as `png, jpg, jpeg` and click **Choose icon**, or use **Choose folder** to pick an exact folder and then its icon. Use PNG or ICO up to 4 MiB and 2048 × 2048 pixels. The first matching rule wins. Use the arrows to reorder rules. The rules apply to local file system entries in system and file type modes. The **File panes** export includes a 64 × 64 copy of each icon. Folder paths must match on the destination computer. Reset this section for all panes to remove the rules and restore the defaults.

[↑ Tasks](#tasks)

### Choose the startup folder

Under **Settings > Startup**, choose the previous workspace, the launch directory, a specific folder, two folders side by side or the home screen. The home screen offers favorites, system locations, drives and a terminal launcher. You can also set the default file view. On the first launch, a folder passed on the command line overrides the first folder. Existing profiles keep their settings.

1. Leave a window open and launch Itinavis again from the system menu or shortcut with the same profile. This works like **File > New window** (**Ctrl+Alt+N**, **⌘N** on macOS).
2. Check that one empty window opens and your original tabs and connections stay in place. Passing a folder opens that folder in a new window. A server shortcut opens the requested server in the running application.
3. Use a different `--workspace` directory to run a separate profile with its own windows and startup settings.

On Windows, if Itinavis is running as administrator, launch it with the same privileges to open a specific folder or server. A regular launch can still open an empty window.

Window size, position, display and maximized or full-screen state are remembered independently of workspace restoration. If that display is disconnected, the window opens within the working area of an available display.

| View | How to navigate |
| --- | --- |
| Detailed list | Press Enter or double-click to open the selected item. |
| Small icons or large icons | Move between items with the arrow keys. Press Enter or double-click to open an item. |
| Gallery | Select an item in the strip to preview it above the strip. |
| Names in columns | Move down the list with Up and Down or between columns with Left and Right. |
| Folder tree | Expand branches with the arrows and click a folder to open it in the list. |
| Columns | Each level you enter stays on the left. The next column previews the selected folder. |

In **Small icons**, **Large icons** and **Gallery**, only the **Itinavis** style shows an up-arrow tile. If the cursor is on that tile when you choose **File Explorer**, **Finder** or **Places** under **View > File browser style**, it moves to the first item. Press **Enter** to open it. In any style, use the up button or press **Backspace** (**⌘↑** on macOS) to open the parent folder.

[↑ Tasks](#tasks)

### Pin a plugin section

You need a plugin that adds a sidebar section. In **Settings > Plugins**, enable **Load at startup** for that plugin and restart Itinavis.

1. In **Settings > Toolbars**, enable **Show sidebar** and click **OK**.
2. Open **Server list** and click **Pin the server list**.
3. Click the plugin’s button below **Saved commands**, then click **Pin section**. Use **↑** and **↓** to select a row, **←** and **→** to collapse and expand groups, and **Enter** to run a command.
4. Click **Hide section**. The server list stays open. Click the plugin’s button again and check that the section is still pinned.

[↑ Tasks](#tasks)

### Find a menu command

**File** includes **Network**. **Tools** opens SSH key and credential managers, terminal and file utilities. **Edit** groups F2 through F8, **Selection** and **Search**. Use **View** for file layouts and **Window** for tabs, panes and workspaces. Open **Help > Keyboard shortcuts** (F1) to check the bindings.

1. To open settings on Windows or Linux, choose **View > Settings > All settings…**. On macOS, use **Itinavis > All settings…**. The **Itinavis** menu also contains **About Itinavis**, **Check for updates** and **Quit Itinavis**.
2. Select **Toolbars**. Under **Main menu items**, choose a menu or submenu and move or hide a command. Click **Apply** in the menu editor, then **OK** in settings.
3. Reopen that menu to check the result. Shortcuts stay active even for hidden commands. You can restore a single menu or reset the whole section.

On Windows and Linux, **Alt** or **F10** opens the menu. Use Left and Right to switch menus, Up and Down to choose an action, Enter to run it and Esc to return. **Settings > General** previews language and theme changes immediately. **Cancel** restores the last applied choices. In **Settings > Toolbars**, show or hide the sidebar and command input, then choose a side or bottom bar to add, remove or reorder its buttons. In **Tools > Launch** you can save local commands. Review the command and working folder before each run. Omit secrets because these commands are stored in plain text.

The magnifying glass at the top right follows **Edit > Find**. It opens **Find files** in a folder, searches output in a terminal and searches the document in Preview or Edit. Click the gear next to **New window** to open **Settings**. Choose the interface language under **General** and the system, light or dark theme under **Appearance**. The two arrows open **Operations** (Ctrl+J). During a batch transfer, the outer ring shows overall progress and the inner ring tracks the current file. Hover for details.

**Change the interface language**

1. Open **Settings > General > Language** and choose **简体中文** to preview Simplified Chinese.
2. Select **应用** (Apply) and reopen Itinavis. The interface stays in Chinese. To discard a preview before applying, select **取消** (Cancel).

The optional top toolbar takes up space only when you add buttons to it. The server list is on the left. Use **F3** for the viewer and **Ctrl+Q** for quick preview.

[↑ Tasks](#tasks)

### Bottom toolbar

1. Open a folder and select a file. If the bottom bar is hidden, enable **Show function keys** in **Settings > Toolbars**.
2. Narrow the window and watch **New folder F7**. When the longest label no longer fits, all buttons show icons and shortcuts. Narrow the window further to see just the icons. Widen it again to bring back the shortcuts and names.
3. Hover over the folder with a plus sign. The tooltip shows **New folder** and **F7** at every width. For an unavailable action, it also explains why.
4. To change the buttons, go to **Settings > Toolbars > Buttons and order** and choose **Bottom**. Use **Add command**, the arrows to reorder buttons or **×** to remove a button. Click **OK**. The order changes without reassigning shortcuts.

[↑ Tasks](#tasks)

### Choose status fields

Under **Settings > Navigation**, choose status fields for all panes or the current pane. Counts and totals for marked items are separate from details of the item under the cursor.

**Window > Change now** (Ctrl+Shift+L) changes the workspace and the active tab's navigation. Switching to one pane hides the others and keeps their sessions open. **Tab** still reaches them. **Also use this layout at startup** saves the same choices for next time. **Window > Startup** (Ctrl+Alt+L) changes the defaults for future launches without changing the open window.

SSH terminals and SFTP files have separate tabs. Use **+** to open a compact menu by the button. The new tab opens in the same pane. **File > New tab** opens the same choices as a submenu for the last active pane. **This computer** shows usage bars when the total and free space are known. Drag a tab to an edge to split the pane. From SFTP, Ctrl+Down focuses the linked shell or opens one if needed.

[↑ Tasks](#tasks)

### Find a setting

1. Open **Settings** with `Ctrl+,` or the gear button. Type part of a setting name or description, such as “hidden”. You can also search for an encoding by name, such as `KOI8-R`.
2. Select a section in the tree. A border highlights matching controls. For example, search for “Ligatures” to find the checkbox in the editor and viewer font settings. Clear the search to restore the full tree. Use the arrows to collapse or expand groups.
3. Select **Plugins** to see all modules and their status. Click the arrow beside **Plugins** and select a name to open its settings on the right. Only plugins with available settings appear here. If there are none, the arrow is hidden. Switching pages keeps pending changes.
4. Where available, choose **Current pane** or **All panes** and check the preview. **Apply** saves without closing, **OK** saves and closes, and **Cancel** discards changes made since the last save. The hidden file and folder bracket switches in **View** affect just the active tab. **Use pane settings** returns it to the saved settings.

On the first save after an upgrade, Itinavis backs up the old `appearance` file as `appearance.bak` and writes versioned JSON to `appearance`. Unreadable files and unknown versions are left intact.

[↑ Tasks](#tasks)

## File panes

### Reopen closed folders

1. Close one or more local folder tabs in the same window.
2. Select the pane where you want them back. If the window is empty, stay on the start screen.
3. Choose **Window > Reopen closed folder** or press **⇧⌘T** on macOS and **Ctrl+Alt+T** on Windows or Linux. Repeat to reopen earlier folders.

The last folder you closed opens first. Each folder gets a tab in the same pane. Once the history is empty, the shortcut leaves the layout unchanged.

[↑ Tasks](#tasks)

### Jump by first letter

1. Open a folder with several names starting with the same letter and click in the file list.
2. Press that letter using the appropriate keyboard layout. The cursor moves to the first match, ignoring case. Folders count too.
3. Press the letter again to advance through matches and wrap to the first. If nothing matches, the cursor stays put. Marked items stay marked.

### Open files and folders

**Ctrl+Enter** on Windows and Linux or **⌘↩** on macOS uses the same action as **Open** in the context menu. On macOS, **Enter** browses a local `.app` folder. On Linux, **Enter** opens a type 2 `.AppImage` as a read-only SquashFS archive without running it. Double-click or use **Open** to launch the application. An AppImage needs execute permission.

Press **Enter** or double-click to run a program or open a file with its default application. **F3** opens the built-in viewer.

**Enter** or a double-click opens a supported archive (ZIP, TAR, `.tgz`, `.tar.gz` or an archive handled by a plugin) like a read-only folder in the current tab. In the archive root, use **[..]** or **Backspace** to return to the containing folder with the archive selected. **Back** and **Forward** work across archive boundaries, including nested archives. To use the system application for an archive, choose **Open** from the context menu. Right-click, or hold the right button if you use it for selection.

Before opening a remote file or an archive member, Itinavis shows the source and temporary destination. Cancelling skips the copy. Changes to a temporary copy are not sent back. Save any changes you want to keep elsewhere before closing Itinavis.

Press **Ctrl+B** to list files in this folder and its subfolders together. The relative folder distinguishes files with the same name. Press **Ctrl+B** again to restore the normal view.

**Alt+Enter** opens properties. Copy the path or URI, check the owner and group when available, or change the Windows read-only attribute or Unix permissions where supported. To navigate matching subfolders in two panes, open the two roots and enable **Link folder navigation**. The second pane stays in place if its folder is missing.

[↑ Tasks](#tasks)

### Navigate crowded tab strips

Tabs fit their titles while space allows, then shrink and show an ellipsis. When tabs or drive tiles extend beyond the pane, you can scroll either strip without switching tabs or drives.

1. Move the pointer over the strip and scroll with the wheel or trackpad. A shadow marks each edge with more items beyond it.
2. Point at the thin scrollbar to widen it and drag the thumb. At the end of the strip, the shadow on that side disappears.
3. Click the visible part of a tab to activate it. You can also drag it to reorder it or drop files there to review a copy to that folder.

[↑ Tasks](#tasks)

### Rename a tab

1. Double-click the tab title. If you have assigned a different double-click action, right-click the tab and choose **Rename tab…**.
2. Enter a name and click **Apply**. Only the tab label changes. To restore the automatic name, repeat with an empty field.
3. Change the action under **Settings > Tabs and shortcuts > Double-click a tab**. Choose **Select only** to disable double-click renaming.

In the tab context menu, **Open** groups new tabs and connections. **Move** sends the tab to a pane or window. With a neighboring pane, use **Arrange panes** to swap their positions.

**Ctrl**-click (**⌘**-click on Mac) to select individual tabs or **Shift**-click to select a range. Right-click a tab and choose **Select all tabs in pane** to include tabs outside the visible area.

Only one pane can have selected tabs. Select tabs in another pane, click inside a terminal or file list, or use the keyboard to resume work there. The tab selection clears. Each pane keeps its active tab, and marked files and command recipients stay selected.

Drag any selected tab to move the selection in its original order. The tab strip shows where the tabs will land. They stay highlighted after the move. Click a tab without holding a modifier key to switch to it and clear the selection. To clear the selection without switching tabs, right-click a selected tab and choose **Clear tab selection**. The same menu lets you group the tabs together, move them to another pane or window, pin them or reconnect failed sessions. Working sessions stay connected.

Click the **×** on a selected tab, middle-click it or choose **Close selected tabs** to review and close the selection in one step. Pinned tabs, locked terminals and tabs with a rename in progress stay open. Closing a tab outside the selection affects only that tab.

To close an entire pane, even when another pane is active, first unpin its tabs, unlock its terminals and finish any renames.

1. Right-click the numbered handle to the left of the tabs and choose **Close pane**.
2. If the pane contains several tabs, review the full list and confirm once. **Cancel** keeps all tabs open.
3. Check that only the chosen pane closed. Closing the last pane leaves an empty window.

Click **+** or choose **File > New tab** for local files, all drives, a local shell or the server list. A live SSH session also offers SFTP and SSH on the same connection. Right-click a tab or right-click **+** to choose a local folder, connect to SSH, duplicate, name, pin or lock a tab. Pinning prevents closing. Locking keeps the folder in place. Each tab keeps its own selection, filter, navigation history and command draft.

Drag a tab along the bar to reorder it, onto another pane to move it, or to an edge to split the pane. Adjacent tabs move aside to show where the tab will land. Release to commit the change. The tab follows the pointer along the strip. Over a pane it floats with rounded corners and shading shows where the content will open. Even compact tabs show an icon, a full badge and the title while floating. The active stripe disappears during the drag. Recipient titles stay underlined. Drag the numbered handle to move a whole pane. Check the miniature tabs and pane number under the pointer. Drop it in the center to swap panes or at an edge to dock it. If you release a pane over the gap between panes, it stays in place. Press **Esc** to cancel a drag.

If a window has only one pane, drag its numbered handle to move the window, even with several tabs open. Press **Esc** before releasing to restore its original position. The active tab and tab order stay the same.

To give a pane its own window, start with at least two panes. Select the tab you want to see in the pane you plan to move.

1. Point at the pane number or the dots next to it. The open hand closes when you start dragging.
2. Drag clear of all Itinavis windows. A full window follows the pointer. Move back over a window to see the miniature tabs again.
3. Release outside. Check that the new window contains one pane with the same active tab, tab order and selection. Press **Esc** before releasing to cancel.
4. To return the pane, drag its number back into the original window. Keep holding the button and move from the center to an edge. The highlight follows the pointer. Release at the bottom edge to dock the pane below the other one.

To move a whole pane between windows, start with a folder tab and a connected terminal in the same pane.

1. Choose **File > New window** (**Ctrl+Alt+N**, **⌘N** on macOS) or launch Itinavis again with the same profile. Place the empty window beside the first one.
2. Drag the numbered handle into the other window. Check the highlighted area. Drop at an edge to split the destination, in the center to swap panes, or anywhere in the empty workspace to fill it. Press **Esc** before releasing to leave both windows unchanged.
3. Drag the pane back by its number. Check the tab order and the active tab. In the terminal, enter a command and check that the existing session responds without a new login.

[↑ Tasks](#tasks)

### Move a tab into a new pane

Put a terminal in its own pane while keeping its session and recipients. Start with several tabs in one pane. To see the underline, [choose a recipient](#choose-recipients) first.

1. Drag the terminal tab off the strip.
2. Move it to the bottom edge of the pane.
3. Release when the lower part is shaded.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="images/tab-drag-en.png">
  <img src="images/tab-drag-demo-en.png" alt="Dragging the underlined bash (1) tab into a new pane below">
</picture>

*The underline stays under `bash (1)` as the tab moves. The new pane opens below the original one. Both marked terminals are still recipients.*

[↑ Tasks](#tasks)

### Turn four tabs into four panes

Start with four folders open as tabs in a single pane. Three drags put all four folders in view.

1. Drag the second tab to the right edge. Release when the right half is shaded.
2. Of the three tabs on the left, drag the middle one to the bottom of the left pane.
3. Drag the second tab from the upper-left pane to the bottom of the right pane.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="images/four-panes-en.png">
  <img src="images/four-panes-demo-en.png" alt="Move three tabs out of the original strip to create a two-by-two grid">
</picture>

*Each pane now shows one of the original folders. To adjust their proportions, [drag a divider](#resize-four-panes).*

[↑ Tasks](#tasks)

### Move a pane with all its tabs

Swap two panes while keeping the tabs in each pane in order. Start with several tabs in the left pane.

1. Hold down the left mouse button on the numbered handle beside the tabs.
2. Drag the handle to the center of the right pane. The pane number and miniature tabs follow the pointer.
3. Release the mouse button. To cancel, press **Esc** before releasing.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="images/move-pane-en.png">
  <img src="images/move-pane-demo-en.png" alt="A pane with three tabs trades places with the pane on the right">
</picture>

*All three tabs are now on the right. Dropping the handle at an edge docks the group on that side.*

[↑ Tasks](#tasks)

### Move tabs between windows

If you already have two windows, drag one tab or several selected tabs by a title. Drop anywhere in an empty workspace. To move them back, drag the same title to the original pane. With **Hide a single tab** enabled, drag the title next to the pane number. Check that the tabs keep their order and the terminal still shows its earlier output.

To create a window as you drag, follow these steps.

1. Start with two or more tabs and a visible tab strip. Drag one tab, or select several in the same pane and drag any selected tab. The selected tabs keep their order and checkmarks.
2. Keep holding the mouse button and move outside the window. A full Itinavis window appears with the grabbed tab under the pointer. A terminal shows its current screen, including when you drag its entire pane. Locked sessions show the lock screen. Move back into the original window to dismiss the preview, or press **Esc** to cancel.
3. Release outside to keep the new window. Drag its only tab to move the window. When the pointer enters another Itinavis window, the moving window disappears and a floating tab shows the drop location. Move back outside to see the window again. Drop the tab on the destination strip, in a pane or in an empty window opened with **Ctrl+Alt+N** (**⌘N** on macOS).
4. Check that the same folder or terminal is active at the destination. Moving the last tab into another window closes the emptied window, including the original main window. Unsaved editor work stays accessible. The last window stays open.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="images/detach-en.png">
  <img src="images/detach-demo-en.png" alt="The Design folder opens in its own window, then returns to the original tab strip">
</picture>

*The Design tab returns to the original window. The second window closes when it has no tabs left.*

[↑ Tasks](#tasks)

### Choose a default local shell

1. In a local folder, press **Ctrl+Alt+P**. Under **Shell or program**, choose an installed shell, for example **CMD** or **Windows PowerShell** on Windows.
2. Select **In a tab**, check **Remember the shell and emulation**, then click **Start**.
3. On Windows, click **+** on the tab strip or open **File > New tab**. Both menus show the shell that will open, including the fallback if the saved shell is unavailable. Choose it and check the new tab title. Itinavis numbers additional tabs running that shell and keeps custom titles.

On Linux and macOS, with no saved preference, Itinavis uses the executable name from `$SHELL` when available. For example, `/bin/zsh` gives the tab the title `zsh` when it opens and after session restoration.

[↑ Tasks](#tasks)

### Move a running terminal to its own window

1. Click inside a terminal. The line along the outer edge of the current tab marks the active pane in both terminal and file views. With tabs hidden, look for the line on the pane header. When the command bar has focus, its caret shows where typing goes.
2. Press **Ctrl+Shift+Enter** (**⇧⌘↩** on macOS) to expand the terminal. With the strip hidden, **Ctrl+Shift+T** still opens the content menu. On Windows and Linux, press and release **Alt** and choose **File > New tab** with the arrow keys to open a tab in the current pane. Press **Esc** to dismiss the menu and repeat the expand shortcut to restore the panes.
3. With at least two tabs, drag the terminal outside the window. You can also right-click it and choose **Move to new window**. Scroll back in the new window to check earlier output. The same shell or SSH session stays connected.
4. To return the only tab of a window, drag it between two tabs of another window. The neighbors move aside before you release. Move away from the bar or press **Esc** to remove the gap. After a successful drop the empty window closes, subject to the usual checks for unsaved work.

[↑ Tasks](#tasks)

### Find the tools for a pane

1. In **Settings > Toolbars**, enable **Show vertical toolbar** and click **OK**.
2. With two panes side by side, use the buttons between them. In other layouts, right-click **+** in the pane you want to use.
3. Check that the actions appear in the order configured under **Side**. The pane menu and both toolbars use the same action icons. The server and command buttons stay at the left edge.

[↑ Tasks](#tasks)

### Resize four panes

1. Start with one pane. Choose **Window > Split side by side**, then **Local files**. Click inside each pane in turn and choose **Window > Split top and bottom**, then **Local files** or the local shell (**Local terminal** on Linux and macOS).
2. Point at either half of a horizontal or vertical divider. The entire connected line lights up. Drag the left edge of the bottom-right pane to the left, or its top edge up, to resize all four panes.
3. To resize just two neighbors, hold the left mouse button on their shared edge until that segment lights up. Drag it and release. The other two panes keep their sizes.
4. Drag either segment close to the other. They snap into line, even if you released the mouse and started a new drag. Once aligned, the whole line lights up again on hover. Double-click a divider to give adjacent panes equal space.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="images/workspace-en.png">
  <img src="images/workspace-demo-en.png" alt="The bottom panes change width, then the right panes change height. The dividers snap back into line.">
</picture>

*The lower panes change width, then the right panes change height. The two segments snap together as they line up.*

[↑ Tasks](#tasks)

### Restore a workspace

1. In **Settings > Startup > Open at startup**, select **Continue where I left off** and click **OK**. The hint tells you whether previous tabs will reopen. Changing the default view in **Window > Startup** keeps restoration enabled.
2. Open several SSH terminals from saved server profiles in two panes. Select a tab in each pane, then quit and restart Itinavis. Check that the tabs return in the same order with both selections intact, even if a session ended before you quit.
3. Close a few tabs and any extra empty window. Restart to check that only the remaining tabs reopen. If you close all tabs before quitting, the next launch restores a single empty window.
4. To start with folders instead, choose **Two folders side by side**, set both paths and click **OK**. On the next launch, you should see those folders with no previous tabs.

Automatic snapshots keep window positions, panes, tabs, active folders, cursor, scroll position, filters and list settings. Each restored local terminal starts a fresh shell in its last reported folder. Commands are never replayed. Saved remote tabs stay disconnected unless you select a startup profile.

On a restored server tab, choose **Connect** to reopen that tab using its saved profile and mode. An SFTP tab also keeps its last folder. Use **Review settings** if the profile is missing or needs changes. Other tabs stay offline.

The badge shows the source of the tab, such as **LOCAL**, **SSH** or **SFTP**. A local file pane stays neutral even when a folder cannot be opened. An active SSH or SFTP connection also stays neutral after an individual file error. Blue marks new output in a hidden terminal until you view it. Yellow means the connection is starting or needs input. Red indicates an offline tab, a failed connection or an ended session. Storage that connects on demand reports the latest folder load. Hover over the tab for details.

Use the circular arrow on a disconnected tab to reconnect. The tab keeps its title and position. A saved connection uses its profile and reopens the last regular SFTP directory when available. Reconnecting does not restore sudo access.

[↑ Tasks](#tasks)

### Request administrator access on Windows

If Windows denies access when you open a local folder or a file in the built-in viewer or editor, you can restart Itinavis as administrator. Save any edits and wait for pending operations first. Approve the Windows prompt to restore your file tabs and retry the item. Terminals and remote sessions disconnect during the restart. Cancelling leaves the current application open. If a drive itself becomes unavailable, the panel switches to the first accessible drive.

The **Administrator** label stays in the title bar of every elevated window, including new windows and instances started as administrator. Commands and plugins also run with these rights. The rights last until you close the application. To return to standard rights, close all elevated windows and start Itinavis normally.

[↑ Tasks](#tasks)

### Check free space

Click a drive button or use the selector for more drives. The active drive shows free and total space when available. Use **Settings > Drives** to show either control or always open the root. Otherwise, each tab remembers its last folder on each drive. Click a path segment to go up to that folder.

**This computer** shows all drives, the **Recycle Bin** on Windows or **Trash** on macOS and Linux, user folders and available pinned locations in the current local pane. Select a label style under **Settings > Drives**. Personal names and icons in the drive overview leave the system volume label intact. To edit the address in place, click the last path segment or press Ctrl+L. Enter opens the path and Esc cancels.

[↑ Tasks](#tasks)

### Adjust list columns

**File columns.** The detailed list distributes spare space among columns that still have their default widths. The name gets the largest share. Setting a different width fixes that column in pixels. Restoring its default width lets it adjust again. Click a heading to sort, then click again to reverse. Name sorting uses the entire filename, including its extension. Equal values in other columns are ordered by ascending filename after all explicit keys. Shift+click adds a secondary sort key, reverses it or removes it. Drag a heading to move it. Drag its right edge to resize it, or double-click the edge to fit a sample of the list. Right-click a heading or use the column button to choose fields, pin the name, switch formats and edit named sets. Local and SFTP lists have separate layouts. Permissions are octal, owner and group are numeric IDs where available. Missing values are distinct from zero.

**View > Names in columns** (Ctrl+F1) fills each column from top to bottom. Columns fit their longest name and keep the detailed list's sort headings, including **Type**. Left and Right scroll across the visible edges, including when the last column is incomplete. **Detailed list** (Ctrl+F2) brings back size, date and other columns. The folder-level navigation mode is separate.

[↑ Tasks](#tasks)

### File pane shortcuts

| Control | Action |
| --- | --- |
| Ctrl+T / Ctrl+W (macOS **⌘T / ⌘W**) | In file panes, duplicate a local tab or choose what to open from a remote tab, and close a tab. With terminal focus, Tab goes to the shell. Use Ctrl+Shift+T or the plus button for a new tab, and middle-click to close a tab. |
| Ctrl+Tab / Ctrl+Shift+Tab | In files and offline terminals, Ctrl+Tab switches to the next tab and Ctrl+Shift+Tab to the previous one. This also works during sign-in and after a disconnect. From a running terminal on Windows or Linux, start with Ctrl+Shift+Tab. Keep Ctrl down and press Tab to continue. If you started in a running terminal, keeping Shift down also moves forward. Release Ctrl to finish. |
| ⌘Tab (Mac) | Switch tabs if macOS passes the shortcut to Itinavis. Use Ctrl+Tab if macOS switches apps. You can also click a tab. |
| Ctrl+C / Ctrl+V | In a file list, copy the marked items or the current item and paste into the open folder. On macOS use Cmd+C and Cmd+V. |
| Ctrl+Alt+T (macOS **⇧⌘T**) | Reopen the last closed local folder. |
| Ctrl+Shift+T / Ctrl+Shift+W (macOS **⌥⌘T / ⇧⌘W**) | Split or close a pane. **Settings > Tabs and shortcuts** can swap these shortcuts with the tab shortcuts. **Reopen closed folder** keeps its shortcut. |
| Tab / Shift+Tab | In a terminal, press Shift+Tab to reach the next pane. Keep Shift down and press Tab again to cycle through all panes, including file lists. Release Shift to finish. In a file list, Tab switches panes and Shift+Tab moves to the previous control. In a terminal, Tab goes to the running program. |
| Ctrl+U | Swap the active pane with its neighbor. |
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
| Space | Toggle a mark. With **Mark and calculate size**, marking a local folder with Space or the right mouse button starts a scan. Dragging starts the scans on release. Remote scans require a separate opt-in. Under **Settings > File panes > Mouse and keys**, choose what Space does and whether right-click opens a menu or marks items. Set **Right mouse button** to **Selection** and drag over rows to mark them. Start on a marked row to clear marks. Hold still until the circle fills to open the menu. In menu mode, right-click directly. Right-click empty space for the current folder's menu. On Windows and Linux, **File and folder context menu** lets you choose **System menu** or **Itinavis menu**. On macOS, use **File, folder and drive context menu**. Remote folders always use the Itinavis menu. |
| Menu / Shift+F10 | Open the context menu of the focused item. If the file cursor is on a marked item, the menu applies to all marked items. Moving the pointer over another file leaves the selection intact. |
| Ctrl+Shift+S | Analyze the current or selected folder, or return to an existing size map. |
| Ctrl+Shift+E | Inspect skipped paths and errors after a partial scan. |
| Ctrl+F (Mac **⌘F**) / Alt+F7 | Open a file search from the file list. With a text preview open, use Alt+F7 to search files. Enter starts it. Select a result with Up or Down, then press F3 to preview or Enter to reveal it. |
| Ctrl+G | Repeat **Edit > Search > Find in list** for the next visible match. |
| Ctrl+F3 / Ctrl+F6 | Sort by name or size. Repeat or click the column heading to reverse. Folders stay first. |
| Ctrl+R (Mac **⌘R**) | Refresh the active folder and clear related size scans. |
| F2 / Shift+F6 | Edit a file or folder name in its row, locally or over SFTP. Press Enter to confirm or Esc to cancel. If the name is taken, correct it in place. |
| F3 / Ctrl+Q | Open the configured viewer or toggle the built-in quick preview. |
| F4 | Open a document in the built-in editor. |
| F5 | Choose a visible destination folder and review the copy. |
| F6 | Review and move the selection to the neighboring file pane. |
| F7 | Create a folder. |
| F8 / Delete | Review the selection for deletion. Shift+Delete (Mac **⌥⌘⌫**) checks **Delete permanently** in a local folder with trash support. [Check how confirmation works](#permanent-deletion). |
| Ctrl+Down | Focus the local command line or switch from SFTP to the linked SSH terminal. |

[↑ Tasks](#tasks)

### Open the system menu on Windows

**System menu.** On Windows, the first right-click opens the full classic File Explorer menu with shell extensions. File, folder and drive menus follow the light or dark theme in Itinavis.

1. On Windows or Linux, under mouse settings, select **File and folder context menu > System menu**.
2. Mark files in a local folder and right-click one of them. In selection mode, hold the button until the menu appears.
3. Check that the commands apply to the entire selection. On Linux, **Show in file manager** and **Properties** appear above the Itinavis commands.

[↑ Tasks](#tasks)

### Context menus on macOS

1. Open **Settings > File panes > Mouse and keys > File, folder and drive context menu**. The default **Itinavis menu** needs no additional permissions. This choice is independent of the file pane layout.
2. Right-click a local file. In the Itinavis menu, **Properties** opens the Itinavis dialog. To use the macOS menu once for the selected files, folder or drive, choose **Open System Menu**.
3. To show it directly on a right-click or two-finger click, select **macOS menu** and click **OK**. Earlier builds called this option **Original Finder menu**. Your choice carries over when you update.
4. Check that the menu appears at the pointer in Itinavis. Displaying it requires neither Accessibility nor Automation access. Press **Esc** to close it and keep the selection.
5. Choose **Quick Look** to preview a selection. Use the arrow keys to switch files and **Esc** to return to the list with the same items marked.
6. Choose **Share…** to see services near the point where you opened the menu. Press **Esc** to cancel without sending.
7. For one file, **Open With** lists compatible apps. **Get Info** can prompt for permission to control Finder. Choose **Show in Finder** to use Finder-only extensions.

[↑ Tasks](#tasks)

### Rename several files

Search, size maps and batch rename open beside the source folder in the same tab strip. Click a tab to switch back and forth. You can drag each tab independently.

**Batch rename.** Select files or folders in one directory and press **Ctrl+M**. On macOS you can also press **⌘⇧R**. The preview opens in the current pane and updates as you type. Press **Ctrl+Shift+Enter** (**⇧⌘↩** on macOS) to see more columns. Press it again to return to the split view. For example, enter `DSCF` in **Find** and `Trip-` in **Replace with** to turn `DSCF0295.jpg` into `Trip-0295.jpg`. Clear **Include extension** to keep replacements in the stem. The contents of the files stay unchanged.

- The name and extension masks start at `[N]` and `[E]`. Try `[YMD]_[C]_[N-4-]` for the modification date, a counter and the last four characters of the stem. Sort the preview to change the counter order.
- Use `a|b` and `x|y` to replace two strings together. In regular expressions, use `$1` for the first capture. **Replace whole name** uses just the substituted match. **F2** opens saved presets. **Name list** loads one name per line or sends the list to a text editor that waits until you close the file.
- Review conflicts and click **Rename**. The tab keeps a log and supports **Undo** until you close it. Operations require a provider that can rename without overwriting existing names. A failed operation attempts to restore the original names. If restoration fails, copy the log before closing the tab.

[↑ Tasks](#tasks)

### Search for files

Open a folder with `report.txt` and `report.txt.bak` to try the following steps.

1. Choose **Edit > Find** with the viewer closed or press **Ctrl+F** (**⌘F** on Mac). **Alt+F7** opens **Find files** directly.
2. Enter `*.txt` in **File name**. Leave **Look in** empty to search the current folder. Click **Start search** and check that both files appear.
3. Enable **Exact match** inside **File name** and start the search again. Only `report.txt` should match. The same buttons work in **Filter by name** (**Ctrl+F12**, **⌘F12** on Mac) and **Filter results**.
4. To search the contents, turn on **With text** and enter a phrase in **Text or byte pattern**. **Match case** applies to both the name and the text. Use **Whole words** or **Insert newline** as needed. Plain text treats `*`, `?` and `+` literally. In **Hex**, `??` matches one byte.

![Exact match leaves only report.txt in the results](images/file-search-en.png)

Each name mask matches part of a name by default. **Exact match** includes the extension. In a mask, `*` matches zero or more characters, `?` one and `+` one or more. For example, `log+.txt` matches `log12.txt` and skips `log.txt`. Escape a literal symbol as `\*`, `\?` or `\+`. Use `C\+\+.txt` for `C++.txt` and `C:\logs\*.txt` for a Windows path in **Filter results**. **Regular expression** disables **Exact match** and uses the pattern as entered. Try `^report[0-9]+[.]txt$`. Saved filters and templates keep their previous matching behavior.

Try `*.txt;*.md | build/ *.tmp` to skip build folders and temporary files. You can also use regular expressions for names. Start in the current folder, limit the search to selected items or enter paths separated by semicolons. Use `@list.txt` for one path per line. Relative paths in a list start at its parent folder. A depth of 0 searches the current level. The search follows the pane's visibility settings by default, skips links and stops at 20,000 matches.

- **With text** supports whole words, regular expressions, missing text, escape sequences and byte patterns such as `4D 5A ?? 00`. Choose UTF-8 with BOM detection, a specific UTF encoding, Windows-1251, Windows-1252, DOS 866 or KOI8-R. Regular expressions read up to 64 MiB of decoded text per file.
- **Advanced** filters by type, size in bytes through TiB, local modification date or age. **Attributes** lets you require or exclude properties such as hidden, system and read-only. For **Duplicates**, combine name, size, date and SHA-256 content checks. You can ignore file extensions.
- **Plugins** combines rules for file properties and content fields. Choose all or any, then select the field, comparison and value for each rule. You can group duplicates by a plugin field. External content providers require local files.
- **In archives** reads ZIP, JAR, EPUB, TAR and TAR.GZ, including two nested archive levels. It can search the XML parts of supported office documents. Each outer archive shares a limit of 50,000 entries and 256 MiB of expanded data across all levels. Compressed inputs are limited to 64 MiB each. Results show the internal path. Navigation and preview target the outer archive. Disable archive search to compare duplicates.
- On Windows, **Everything** lets you choose a trusted local `es.exe` and explicitly enable the running index service for this search. Only the current folder on a fixed local drive is supported. Itinavis checks candidates and applies the same filters. Index results omit unindexed files. The query times out after 15 seconds and accepts up to 100,000 paths or 32 MiB of output.
- Save named criteria in **Search templates**. Applying a preset fills the form without starting the search. It clears the index selection. The workspace stores criteria, including search text and paths, in `search-presets.json`.

**SFTP.** Recursive search runs `find` over SSH, applies the depth limit on the server and descends only into selected folders when searching a selection. One SFTP listing suffices for a name search in the current folder. For plain UTF-8 text, Itinavis runs `grep` in batches on files that pass the filters. It reads files over SFTP when the server cannot give a reliable answer or the query needs local decoding, Unicode word boundaries or regular expressions. The status shows the active command, why Itinavis switched to SFTP, and how many files needed a separate content check.

[↑ Tasks](#tasks)

### Work with search results

**Results and background tasks.** Stop a search to keep partial results. Sort or filter the results and use **Show in pane** to place a copy of the visible rows above the file list. Right-click a result to copy paths or remove the row without deleting its file. From the keyboard, use **Tab** to focus the results, select a row with **↑** or **↓** and press **Menu** or **Shift+F10**. Opening a result clears the pane's name filter.

Use **Hide criteria** to make room for results. **Reset** clears all conditions. **Ctrl+Shift+S** offers a size map for the current or selected folder. From a measured folder's quick view, open the detailed report to reuse the existing scan.

Each search and size map has its own tab. Switch to another tab or press **Esc** to work while tasks run. A blank search closes on Esc. Use the tab strip to return, or reopen a task from **Edit > Search > Find files** or **Tools > Disk usage**. Press **Ctrl+Shift+Enter** (**⇧⌘↩** on macOS) to expand the task. Press it again to restore the panes while the scan continues. **Ctrl+W** closes the current task and removes it from the list.

**Navigation.** When you enter a folder, the cursor starts on `[..]`. Press Enter or double-click the row to go up. The cursor returns to the folder you left if it is visible. The row stays first even in an empty or filtered list. The `\` or `/` button jumps to the root, where the first available item is selected. You can show a disabled `[..]` row there. F7 creates folders in the current directory, including when the list is empty.

**Select the current folder.** In a folder such as `/Users`, press Space on `[..]` to mark `/Users`, measure its size, or both, according to your folder settings. The size appears on the row. Right-click `[..]` to open the menu for `/Users`. If the right button marks items, click to toggle the mark or hold to open the menu. Marking the folder clears marks on its contents and vice versa. At the root, `[..]` is for navigation only.

[↑ Tasks](#tasks)

### Select files with a rectangle

1. Open a folder with several items. Press the left mouse button in empty space below the list or between tiles. In the gallery, use the thumbnail strip.
2. Drag across the items you want. Shrink the rectangle to remove items. Hold **Ctrl** (**⌘** on macOS) when starting to keep earlier marks.
3. Release the button. The rectangle disappears and the marks remain. Starting on an item drags files instead.

[↑ Tasks](#tasks)

### Display and filter names

**File names.** Toggle folder brackets in **View** or **Settings > File list**. They only affect display. Rename from **Edit**, the row menu or F2. With the terminal focused, F2 goes to the shell. Windows uses the Hidden attribute and has a separate switch for System. Unix and SFTP use a leading dot. Showing and dimming hidden items are separate options. On Windows, names beginning with a dot and badges for hidden and system items have independent controls. Use **Edit > Selection** to mark or unmark by mask or invert marks.

**Filter by name** matches part of a file or folder name by default and ignores case. Turn on **Match case** to distinguish uppercase and lowercase. With **Exact match** enabled, use `*.log` for names ending in `.log` or `part-?.txt` for a single character after the dash. The filter follows the pane across folders. Hiding an item clears its mark. Each pane remembers up to 32 recent filters.

[↑ Tasks](#tasks)

### Run a local command

**Local commands** run in the current folder. Each local tab keeps up to 100 commands in memory and separate drafts for the last 100 folders. Up and Down recall history in a single-line draft. In multiline drafts they move the cursor. Down past the newest command restores your draft. Esc returns focus to the files. Use `cd` followed by a path to change folders. Other commands run separately in `cmd.exe` on Windows or `/bin/sh` on Unix. The output area shows up to 16 KiB. Press Ctrl+Down to focus it. Use the clock button to copy the folder path, recall a command without running it or clear this tab’s command history.

[↑ Tasks](#tasks)

### Drive context menu

In a local pane you can open a drive menu without changing folders. On Linux, device operations require GIO and the `gio` utility.

1. Press **Alt+D** to open **Choose drive**. In **Places** and **File Explorer**, the button to the left of the path opens the same list. You can also find the drive on the tile strip, in the sidebar or in **This computer**.
2. Right-click or two-finger click the drive. In **This computer**, you can also select a drive with the arrow keys and press **Menu** or **Shift+F10**. The gear on the right opens the Itinavis settings for the drive name and icon.
3. Windows opens the classic File Explorer menu with **Eject** when available. On macOS, the Itinavis menu offers **Open in New Tab**, **Properties** and **Open System Menu**. With **macOS menu** selected, the native volume menu appears over Itinavis. Check the volume name next to **Eject** before ejecting. On Linux, Itinavis offers file manager commands and **Unmount**, **Eject** and **Safely remove drive** when available for that volume.
4. Press **Esc** to close the context menu. If you started in **Choose drive**, the list stays open. Use the arrow keys to select another drive or press **Esc** again to close the list. Check that the original folder is still open.

Right-click the drive selector to open the current drive’s menu. On Windows, **This computer** and **Recycle Bin** have their own system menus, including in the **Choose drive** list.

On Linux, **Open in file manager** opens the selected volume, **Copy path** copies its mount point and **Properties** requires a file manager that supports FileManager1. If the system refuses to unmount a volume, Itinavis shows the reason and keeps the volume in the list.

[↑ Tasks](#tasks)

### Eject a drive or disk image on macOS

1. Connect an external drive or open a DMG. Select the **Finder** or **Places** layout and open a folder on another drive.
2. Under **Locations**, click **Eject** to the right of the volume name. The button appears only for volumes that macOS allows you to eject.
3. Check that the volume disappears and the original folder stays open. If macOS reports that the drive is busy, close files that use it and try again.

[↑ Tasks](#tasks)

### Open the system trash

Use a local file pane. Remote drive lists only show locations on the server.

1. Open **Choose drive** (**Alt+D**) or go to **This computer**.
2. Find **Recycle Bin** on Windows or **Trash** on macOS and Linux. Click it once in the drop-down list or double-click it below the drives in **This computer**. In either view, you can select the item with the arrow keys and press **Enter**.
3. Check that the system file manager shows your deleted items or an empty trash. The original folder or drive overview stays open in Itinavis.

On macOS, Finder may need permission to receive commands from Itinavis. On Linux, the desktop file manager must support `trash:///`.

[↑ Tasks](#tasks)

## Transfers

### Copy a file to a server

Upload a local file and check its destination without leaving Itinavis. You need a [saved profile](#save-an-ssh-profile) with SFTP enabled and write access to the destination. Use a test file with a unique name. The example uses the **Web** profile and a folder called `releases`.

1. Open the local folder in the left pane.
2. Switch to the right pane, adding it with **Ctrl+Shift+T** (**⌥⌘T** on Mac) if needed.
3. Open **Server list** with **Ctrl+N** (**⌥⌘S** on Mac).
4. Click the folder icon to the right of **Web** to open SFTP.
5. Open the target folder on the server.
6. Select the local file, here `website.zip`.
7. Press **F5**.
8. Check the server and folder in the copy dialog.
9. Press **Enter** to start the transfer.
10. Press **Ctrl+J** to open **Operations**.

![Local file selected on the left with the destination and transfer progress on the right](images/sftp-copy-en.png)

*The check mark identifies the file. The progress bar is below **To · Web · /srv/en/releases**.*

Close **Operations** with **×**. Check that the right pane contains `website.zip` with the same size as the local file. For a small file the transfer may already have finished when you open **Operations**.

[↑ Tasks](#tasks)

### Copy between panes

1. Open two file panes. Open the destination folder in the other pane or show the same local folder in both panes to create a copy next to the original.
2. Select a file or mark several items in the source pane. Click **Copy** at the bottom of the window or press **F5**. Itinavis checks every column, including file panes below SSH terminals. A different writable folder takes priority.
3. If several folders qualify, highlight the destination with the arrow keys and press **Enter**.
4. Check the destination. For a single item you can edit **Copy name** now. Press **Enter** to copy or **Esc** to cancel.
5. When names match and **Ask each time** is selected, choose **Keep both** to create `report (2).txt` alongside `report.txt`, type a different name and click **Use this name**, or choose **Skip**. **Replace file** is available for two distinct files. Check the name and contents of the copy in the destination folder.

[↑ Tasks](#tasks)

### Copy local files through the clipboard

1. Select a local file or mark several files. Press **Ctrl+C** on Windows or **⌘C** on macOS. To use the menu, right-click a selected file and choose **Copy**. If the right button marks files, hold it down or press **Menu** or **Shift+F10** on a marked file. **Copy path** copies text only.
2. Open another writable folder in Itinavis, File Explorer or Finder. Press **Ctrl+V** on Windows or **⌘V** on macOS. You can also right-click an empty area and choose **Paste** if the menu offers it.
3. If Itinavis asks for confirmation, check the destination and press **Enter**. Verify that every selected file appears in the destination.

[↑ Tasks](#tasks)

### Drag local files out of Itinavis

1. Place a writable destination folder in File Explorer on Windows or Finder on macOS beside the Itinavis window.
2. In a local pane, drag a file or folder out of the window. To drag several items, mark them and drag one of the marked rows. Dragging an unmarked row takes only that item. Copy remote or archive entries to a local folder first.
3. Check the action shown over the destination. Windows and macOS show one system preview from the start, including when you return to Itinavis. File Explorer normally moves items on the same drive and copies them across drives. Hold **Ctrl** to copy, **Shift** to move or **Alt** to create a shortcut. On macOS, look for the file icons and the count for a group. Hold **Option** over a writable folder in Finder to copy.
4. Release to apply the displayed action or press **Esc** to cancel. Check the destination and the originals. A move removes the originals from their previous folder. A copy or shortcut leaves them in place.

Release over the same folder to cancel.

### Drag files into Itinavis from a file manager

1. Open a writable local folder in Itinavis. Drag a file into it from File Explorer, a Linux file manager (X11) or Finder.
2. Before releasing the mouse, choose the action. On Windows and Linux, **Ctrl** copies, **Shift** moves and **Ctrl+Shift** creates a Windows shortcut or a Linux symbolic link. **Alt** also creates a shortcut on Windows. On macOS, Itinavis proposes a move if Finder allows it and all items are on the destination volume. Otherwise it proposes a copy. Hold **Option** to copy, **Command** to move or **Command+Option** to create a symbolic link.
3. Check the operation and destination in the confirmation dialog. If either side does not support the action, choose another. Press **Esc** to cancel and check the original is intact. After confirming a move, verify the file exists only in the destination.

[↑ Tasks](#tasks)

### Other transfer options

1. Open two different folders. Drag a row onto another pane, a folder, a background tab or a second Itinavis window. Dragging a marked row includes the marked set. Dragging any other row includes just that item.
2. Choose the action before releasing. Windows defaults to a move on the same drive and a copy between drives. Use **Ctrl** to copy, **Shift** to move and **Alt** or **Ctrl+Shift** for a shortcut. On Linux use **Ctrl**, **Shift** or **Ctrl+Shift** respectively. On macOS, the default is to move within a local volume and copy between volumes. Hold **Option** to copy, **Command** to move or **Command+Option** to create a symbolic link. Pressing **Control** alone during a drag keeps the default. Shortcuts and symbolic links require local folders at both ends.
3. Check the operation and destination. For a link, the button reads **Create shortcut** on Windows and **Create symbolic link** on macOS and Linux. Press **Enter** to confirm or **Esc** to cancel. Resolve any copy or move conflicts. A move removes the original from the source folder. A shortcut or symbolic link leaves it in place.

[↑ Tasks](#tasks)

### Resolve a background conflict

1. When copying to a folder that already contains a file with the same name, choose **Ask each time** and start the copy.
2. If you switch to another application before the conflict, Itinavis asks the desktop to signal the waiting window. Your typing stays in the other application. The signal depends on system settings and desktop support.
3. Return to Itinavis and choose **Resolve** in **Operations**. Make a choice and check that the job leaves **Needs a decision**. Returning to the window or cancelling the job clears the request.

You can also drop files on a folder row in the same pane or drag them in from File Explorer. Pasting into a file list targets its open folder. When files come from several folders, confirm each source folder separately. For remote files, keep the source tab connected until you paste.

On compatible SSH servers, Itinavis asks the server to copy the data using the SFTP `copy-data` extension. File contents stay on the server during the copy. This works across separate connections regardless of their display names when the endpoint, verified host key, login, route and filesystem context match. Elevated sessions, incompatible servers and resumed transfers use the client data path. Optional content verification reads both files through the client.

[↑ Tasks](#tasks)

### Reorder jobs and limit transfer speed

In **Ctrl+J**, set a job’s priority and move waiting jobs within the same priority. The speed limit in KiB/s applies across windows to transfers that pass through the client. Enter zero for unlimited speed. Server-side copies and renames are exempt. After restarting, review interrupted local copies before resuming them.

**F6** uses the same destination picker to move files. Multiple file transfers show both overall and current file progress. Review the selection, size and final path before confirming. With one pane use **Edit > Copy to folder** or **Move to folder** and choose a tab, a bookmark or an explicit path. For a single item you can specify a new name. After confirmation, switching tabs leaves the destination unchanged. **More options** includes masks to include or exclude (`*`, `?`, separated by `;`), preservation of supported timestamps and attributes, content verification and queuing.

**Ctrl+J** opens the queue and per-item logs. Up to two operations run at once. **Settings > Transfers and deletion** controls sequential execution, collision defaults, verification, notifications, duration and sound. Choose separate alerts for connection, loss of connection, file operations, synchronization and errors. A job that needs a decision frees its running slot. Return to the question from the queue. Choose skip, keep both, a different name or path, merge folders, or replace a file as appropriate. Replacing older files requires comparable timestamps. A decision for all similar cases applies only to that job. Saved defaults are limited to asking, skipping or keeping both.

Local and SFTP files use temporary names. S3 uses conditional requests. A move can rename a file on the same filesystem or copy and verify it before removing the source. Skipped files remain in place. If source removal fails, retry that step or keep both copies. On SFTP, replacement uses a temporary backup name and is not atomic. A lost connection can leave a `.itinavis-*.bak` file on the server. Interrupted local copies can resume after checking the partial file. Other transfers restart the interrupted file.

Cancelling leaves completed changes in place. After an interruption **Ctrl+J** offers eligible local copies for review. Moves and deletes are never replayed automatically. Confirming exit with unfinished operations cancels them and waits for file activity to stop.

[↑ Tasks](#tasks)

### Permanent deletion

Use a disposable file in a writable local folder with a recycle bin. SFTP has no recycle bin. **Permanent deletion cannot be undone.**

1. In **Settings > Transfers and deletion**, check that **Confirm permanent deletion** is on. This is the default. Click **OK**.
2. Select the file and press **F8** or **Delete**. Review the list, including any nested items. **Delete permanently** is unchecked, so confirming would move the selection to the recycle bin. Press **Esc** and check that the file remains.
3. Press **Shift+Delete** (on Mac, **⌥⌘⌫**, Option+Command+Backspace) or choose **Edit > Delete permanently**. The box is now checked. You can change it either way before confirming. The choice applies to this operation only.
4. To delete the test file permanently, leave the box checked and press **Enter** once **Confirm** is ready. Check the result in **Ctrl+J**.
5. To skip future prompts where there is no recycle bin, use **Tab** to reach **Don't ask again for permanent deletion** and **Space** to tick it before confirming. Cancelling leaves the setting unchanged.

![Permanent deletion of Example.txt with Confirm focused and future prompts enabled](images/delete-en.png)

*Shift+Delete opens the review with Delete permanently checked. Check the file name before confirming.*

With confirmation off, **F8** or **Delete** on SFTP starts deletion after preflight, even after a restart. Unsupported links still stop preflight. The local recycle option remains available and a recycle failure stops the operation. Turn **Confirm permanent deletion** back on to restore the prompt.

[↑ Tasks](#tasks)

## SSH profiles and bookmarks

### Save an SSH profile

Save a connection so you can open a terminal or a folder from the same server entry. Enable the SSH and SFTP plugins. Get the host, port, account name and sign-in method from the administrator.

1. Press **Ctrl+N** (**⌥⌘S** on Mac).
2. Click **+** in **Server list**.
3. Choose **SSH / SFTP** if another connection type is selected.
4. Give **Profile name** a recognizable value such as `Web`.
5. Enter the host in **Server**.
6. Set **Port** to the supplied SSH port.
7. Enter **Username**.
8. Set up the [sign-in method](#choose-a-sign-in-method) for this account.
9. Click **Save**.

Find **Web** in the list. When you [open the connection](#open-a-server-with-one-click) for the first time, compare the host key fingerprint with the one supplied by the administrator before accepting it.

The terminal tab shows the connection name, such as **develop**. File tabs include the current path, such as **develop · /srv/logs**. When space is tight, the beginning of the path is shortened to keep the current folder visible. Additional tabs of each type get separate numbers, such as **develop 02**. Right-click a tab and choose **Rename tab** to give it a personal label. Clear the field to restore automatic naming. Hover to see the connection and the full path. The terminal shows a folder only when its shell has reported a current one.

[↑ Tasks](#tasks)

### Quick connect

Enable the plugin for the protocol you need and get the address and sign-in details from the server administrator.

1. On the start page, find **Quick connect** above the `user@host:22` field. With tabs open, press `Alt+Q` or click the lightning bolt next to Search at the top right or in the server list. The field above the server list filters the list.

   ![Quick connect field and separate Connect button on the start page](images/home-host-en.png)

2. Enter an address such as `dev@host.example:2222` without a password. A bare host uses SSH on port 22. For files, use `sftp://dev@host.example`. Press `Enter` or click the lightning bolt to the right of the field on the start page. This starts the connection immediately without saving a profile. In the compact dialog, press `Esc` to cancel before connecting.

   ![Quick connect dialog opened with Alt+Q](images/enter-host-en.png)

   If the address or port is invalid or DNS cannot resolve the host, the error appears below the field. The original address stays in the field. Correct it and press `Enter` again. To complete an address in **Connect…**, press `Alt+Shift+Q`. The form reuses the parts you entered.

   ![Port error with the full address still in the field](images/quick-error-en.png)

3. Verify the host fingerprint before accepting it and complete sign-in. Check the address in the opened terminal or file pane.

**Connect with additional settings**

1. Click the chain button **Connect…** below the address field or press `Alt+Shift+Q`. If you typed an address on the start page, the form fills in the server, username and port. You can still change them before connecting.

   In either toolbar, click the arrow or right-click the lightning bolt to see both actions and their shortcuts. Both are also available under **File > Network** and the **+** new tab button.

   ![Both connection actions beside Search](images/connection-menu-en.png)

2. Check **Protocol**, **Server** and **Port**. An address without a scheme uses SSH. For files choose **SFTP** or enter `sftp://dev@host.example`. Choose **SSH terminal and SFTP** to open both. The protocol list depends on the enabled plugins.
3. For SSH, enter your username and choose **Authentication** or select **Saved credentials**. With an active SSH connection you can use it as a jump host for this login. Choose **New tab** or **Adjacent pane** under **Destination**. Enable **Save server** to keep the profile or **Show the connection dialog at startup** to open the form next time.
4. Choose **Connect**. Verify the host fingerprint before accepting it. Check the address in the opened terminal or file pane. Saving a profile keeps connection settings and leaves the password in its separate store.

![SSH connection form](images/quick-connect-en.png)

**Connect to a different type of terminal**

1. Enable the plugin for the protocol you need and open **Connect…** (`Alt+Shift+Q`). In **Protocol**, choose **Telnet/TLS**, **Telnet**, **Raw TCP**, **Serial**, **Named pipe** (Windows) or **Unix socket** (Linux and macOS).
2. Enter the endpoint. Check the port or device settings, **Emulation** and **Line ending**. For a network connection you can also enter `telnets://host.example`, `telnet://host.example` or `tcp://host.example:8080` in Quick connect.
3. Choose **Connect** and check the new tab for the device response or a connection error.

![Telnet over TLS in Connect](images/quick-stream-en.png)

[↑ Tasks](#tasks)

### Manage SSH keys and credentials

1. With the SSH plugin and a running OpenSSH agent, open **Tools > Manage agent keys…**. Choose **Add…**, select your private key file and enter its passphrase if required. Check the type, comment and fingerprint in the list. To stop using a key, select it, choose **Unload** and confirm. Its file stays on disk.
2. Open **Tools > Manage saved credentials… > Add…**. Enter a unique **Title**, **Username** and **Authentication** method. Select a key file if needed. To save a password, unlock the operating system store (Windows Credential Manager, macOS Keychain or the default Secret Service collection on Linux). Choose **Save**, then look for the entry under **Saved credentials** in the **Connect** dialog.
3. Select an entry to **Edit** it or use **Change password…** to replace the saved password after changing it on the server. **Remove** asks for confirmation. Verify that the entry no longer appears when you reopen the connection dialog.

![Build credential using the OpenSSH agent](images/saved-credentials-en.png)

**Change a stored password**

1. After changing the password on the server, open **Tools > Change saved password** and select the password account by title. If there are no password accounts yet, the credentials manager opens.
2. Enter the new password, save it and check it on the next sign-in. This changes only the local copy.

**Prepare SSH keys**

1. Enable the SSH plugin. Open **Tools > Create SSH key pair…**. Under **Key type**, choose **Ed25519**, **ECDSA (P-256)** or **RSA (4096)**. To convert an existing key instead, open **Tools > Convert private key to OpenSSH…**, choose the source and enter its passphrase if encrypted.
2. Enter and repeat the new passphrase. Click **Choose destination…** and choose an unused file name. Check the fingerprint and the two files. Keep the encrypted private key private. The companion file ending in `.pub` contains the public key.
3. Open **Tools > Public-Key Assistant** and click **Choose public key…**. Compare the SHA256 fingerprint, then choose **Copy public key**. If your server uses the standard OpenSSH location, add this line to your account’s `~/.ssh/authorized_keys` using your usual administration process. Keep the current session open until a new login succeeds.

![Create an encrypted SSH key pair](images/create-ssh-key-en.png)

**Extract a certificate key**

1. Open **Tools > Export public key from certificate…** and click **Choose certificate…**. Select an OpenSSH certificate or an X.509 certificate in PEM or DER.
2. Click **Choose destination…**. Verify the fingerprint and the resulting OpenSSH or PEM public key. The source certificate stays unchanged.

[↑ Tasks](#tasks)

### Find a saved server

**Ctrl+N** (on macOS, **⌥⌘S**), the left edge button and **File > Network > Server list** open the same list. An unpinned list hides when you move focus outside it or switch windows. Pin it to keep it beside the files. Use the same button to bring it back. Search by name, group, host or username, open a saved profile or choose **Quick connect**. Verify an unfamiliar fingerprint before saving the host key to `~/.ssh/known_hosts`. A changed host key pauses sign-in. Compare the old and new SHA-256 fingerprints. Verify the new one independently with the administrator or hosting console before confirming replacement. Cancel if you cannot verify it. Revoked keys and ambiguous records stay blocked.

Click a folder arrow to expand or collapse its branch. The lines connect each server to its folder. Search opens matching branches. Collapse one to compare results in other folders, then clear the filter to restore the previous tree.

1. Press **Alt+I** for the server filter or **Alt+Y** for the command filter. This also opens a hidden list. Press **Ctrl+F** in the tree or choose **Find…** on the toolbar. Enter a query and select **Server name**, **Host**, **Description** or **Folder name**. Enable **Match case** if needed. Press **F3** for the next match. The tree opens the matching branch.
2. Select a server and press **Ctrl+D** or choose **Duplicate…**. Review the proposed name. For SSH you can change the host and port. Confirm and check that the new profile appears beside the original. **Alt+Enter** opens properties and **Ctrl+Shift+C** copies the path. On a folder, **Alt+Enter** opens **Folder properties** with the full path and counts of nested folders and servers. Choose **Edit SSH profiles…** and review the list before saving. This covers available SSH profiles throughout this branch regardless of filters and check marks.
3. Press **F2** or make a separate single click on the selected name to rename a server or folder in place. **Enter** saves and **Esc** cancels.
4. Drop a row in the middle of a folder to move it inside. A line at the edge marks the insertion point and switches to manual order. Modifiers always move the row. **Reset to alphabetical order** clears the manual order.

Click a server to select it. Double-click its name or press **Enter** to open an SSH terminal by default. Choose **Manage > Double-click** to switch to SFTP files or both tabs. To override this for one server, right-click its name and choose **Double-click**. **Use defaults** restores the shared action.

[↑ Tasks](#tasks)

### Open a server with one click

1. Enable the SSH and SFTP plugins and open **Server list**. Hover over the three icons to the right of a server name to see their tooltips.
2. Click the terminal on the left for SSH or the folder on the right for SFTP. To open both, click the middle button with a horizontal divider. In a new pair of panes, check that the SFTP files appear above the SSH terminal.

The double-click setting leaves the buttons in the same order. If only one connection method is available, only that button appears. Storage-only profiles show the folder.

**Open servers in a specific pane**

1. Open two panes. In **Server list**, set **Double-click** to **SFTP files** for one server and **SSH terminal** for another. A profile set to **Use defaults** follows **Manage > Double-click**.
2. Select both servers and drag either row onto the other pane. Check that it gains one tab per server in list order, even if it was inactive. The server list keeps its order.
3. To open files or terminals for the whole selection, drag the folder or terminal icon on a selected row or above the list. The middle **Both** button works by click only. If any selected row would open both tabs, dragging the rows to a pane opens nothing. Double-click to use both channels.

Click a server to select only that row, even if it was part of a larger selection. The count reads **Selected · 1** even with checkboxes hidden. Ctrl-click to toggle a server or Shift-click to select a range of servers or groups. A selected collapsed group includes its contents. Expand it to select individual servers. Double-click a selected server to open the selection in list order using each profile’s launch mode. Delete and the trash button show the same confirmation list. The editor’s **Connect** button keeps its own connection mode, including any imported setting.

[↑ Tasks](#tasks)

### Adjust row height and selection checkboxes

1. In **Server list**, expand a folder with saved servers. Rows are compact by default. Turn on **Manage > Show descriptions, login and address** to see a second line below each server name. Folder rows grow to the same height. Turn the option off to return to compact rows. The setting persists after a restart.
2. Click **Show selection checkboxes** next to the sort menu. A checkbox appears above the selection column.
3. Search for a name and tick the checkbox above the column. It applies to all matches, including those in collapsed folders. Clear the search with the cross and check the selection. Click **Clear all** to remove all marks.

[↑ Tasks](#tasks)

### Work with several saved servers

Both lists have four buttons to the left of the gear in the header. The plus creates an item, the folder with a plus creates a folder, the arrow entering a file opens **Import** for servers or **Open TOML** for commands, and the circular arrows refresh the list. The gear in **Server list** opens **Manage**. The pin keeps the panel open. The magnifier next to the server filter opens **Find…** (`Ctrl+F`).

The server list, saved commands and recipients use the same double checkmark for **Select all** and eraser for **Clear all**. In the server selection row, the lightning bolt to the left of the scissors opens **Quick connect** (`Alt+Q`). Use the arrow beside it for **Connect…** (`Alt+Shift+Q`). In the command list the paper plane in the same position is **Send command**. Both lists group **Cut**, **Copy**, **Paste** and **Edit** beside **Delete**. Use the button before the pencil to duplicate a server or pin a command to the top toolbar. In narrow panels use the context menu for clipboard actions.

1. In **Server list**, drag over the rows with the right mouse button held down. Release it and check the number of selected servers at the top of the menu. Right-clicking leaves the selection and its count unchanged. On an unselected row the menu applies only to that server.
2. The count above the tree shares a row with the same icons as each server. For the checked servers, the terminal opens SSH, the two panes open SSH and SFTP in separate tabs and the folder opens files. The pencil next to the trash button opens **Edit** for the selected profiles. Check the tab names or review the profiles before saving. With the corresponding plugins enabled, choose **Connect in tabs** for SSH terminals or **Open SFTP tabs** for files in the current pane. **Connect in a new window** and **Connect in a new tab group** use the saved launch actions in one new window or one adjacent pane. Check that the tabs follow folder order. Each command skips incompatible profiles.
3. To move or duplicate profiles, choose **Profiles and folders > Cut** or **Copy**. In the same list, right-click a folder or the empty area at the root and choose **Paste into this folder**. Check the destination. Copies get new IDs, and a number distinguishes duplicate names.
4. To save only the marked profiles and their parent folders, choose **Profiles and folders > Export selected profiles…**. Open the JSON file with **Import JSON** in settings to review it. The file omits passwords and private key paths. On Windows and Linux with a desktop directory, **Create desktop shortcuts** in the same submenu creates one shortcut per available profile. Open a shortcut to check that it uses the saved server. Some Linux desktops require you to allow launching the shortcut.
5. Under **Search and tree view**, choose **Find…** or **Find next**. Use **Expand all** and **Collapse all** to change the tree view. **Ctrl+F5** reloads saved profiles. Under **Manage**, select **By name**, **Logical** or **Manual**. **Show file transfer sessions** controls the visibility of file sessions in the list.

![Compact rows with SSH, both tabs and SFTP buttons and the context menu for two selected servers](images/server-menu-en.png)

*The three icons open SSH, both views or SFTP, from left to right.*

[↑ Tasks](#tasks)

### Restore the default terminal appearance

1. Select the SSH servers whose font or colors should follow the defaults.
2. Right-click a selected server and choose **Reset appearance**. This clears manual appearance fields and disconnects the terminal profile. Saved designs and other connection settings stay intact.
3. Open a new SSH tab and compare it with an unselected server. Check **Default settings** if a server-list font still overrides the application font.

To prefill new SSH profiles, have the path to your private key ready if you use one.

1. Open **Settings > Server manager**. Fill in **Default SSH username** and use **Choose key file** for **Default private key file**. Either field can stay empty. Click **OK**.
2. Open **Server list** and click **+**. Check the username and key path, then edit them for this server if needed. A default key selects key authentication.
3. Save the profile. Change the defaults and reopen the saved server. Its username and key should stay the same.

[↑ Tasks](#tasks)

### Organize profiles into groups

Use **+** in the server list to add a server. The editor shows just one profile. **Save** returns to the list. **Connect** uses the form without saving its changes. To add a server to a group, right-click the group. The folder button creates a group. Right-click empty space in the list to add a server, create a group or import profiles. This menu also works when the list is empty.

Drag the divider to resize the sidebar. A double-click resets its width. The filter switches between all servers, favorites, recent connections and active sessions. **By name** sorts groups and servers within their parent. **Manual** restores the saved order and enables moving servers from the context menu. New groups start collapsed. The sidebar and server picker share selections and restore the order and expanded folders from `ssh-profiles.tree.json`.

- Check groups, including empty ones, or individual servers. **Select all** includes matches in collapsed folders. **Clear all** removes the marks.
- Press **Delete** or use the trash button above the list. It targets the checked items, or the current row if nothing is checked. Review the list before confirming. Removing a whole group includes its nested groups and servers.
- **Manage > Clear server list** removes all saved servers and groups after confirmation, including those hidden by a filter. Open sessions stay connected and stored keys are kept.
- **Import > Undo last import** appears while the imported catalog is unchanged. Review the counts before confirming. Sorting or expanding folders leaves this option available.

[↑ Tasks](#tasks)

### Choose a sign-in method

In **Other ways to sign in**, choose a private key file or an encrypted copy from **Itinavis keys**. Selecting a key starts a new attempt. Cancelling the file picker leaves the current prompt in place. The OpenSSH agent and Pageant on Windows use keys you have already loaded. Use **Server prompts** for a one-time code or a series of questions.

To reuse a key with OpenSSH, start the local agent before connecting. On Windows, first [set up the SSH agent and Git](#ssh-agent-and-git-on-windows).

1. Sign in with a key that the agent does not yet hold. Check the fingerprint in the prompt after sign-in.
2. Choose **Add key** to allow other clients of that agent to use the key, or **Skip** to keep it out of the agent. The session stays connected even if the agent cannot add the key.
3. Run `ssh-add -l` with the same agent to check the fingerprint. The next sign-in can use the matching key from the agent. If the agent is unavailable, Itinavis skips the prompt.

The connection tab shows the current step, prompts, cancellation and retry options. An explicit authentication method takes priority. Automatic sign-in can use the OpenSSH agent, configured or default keys, and an interactive password prompt when supported. Key passphrases and server passwords have separate prompts. By default each secret is used once. Select **Until app exit** or the system store (**Windows credentials**, **macOS Keychain** or **Linux Secret Service**) before submitting to reuse it after successful sign-in. Passwords belong to the server profile and username. A passphrase applies to the same encrypted key across profiles, even if its file path changes. Replacing or re-encrypting the key requires entering the passphrase again.

[↑ Tasks](#tasks)

### Choose servers, commands and settings from XML

Use an unencrypted XML export in UTF-8 or UTF-16 with a byte order mark. The limits are 32 MiB, 4,096 sessions and 2,000 saved commands. Passwords, private keys, scripts, trusted hosts and global application settings stay in the source.

1. In the **Server list** header choose **Import > SecureCRT / SecureFX XML…**, or open **View > Settings > Import settings** and choose **SecureCRT / SecureFX XML…**. Open the file. Click **Servers** or **Saved commands** to switch trees. The checkbox beside each button controls the entire tree. Expand folders to select individual entries or check a folder to include its descendants.
2. Open **Details** beside a command to read its text and check the destination folder. To import only commands, clear **Servers**. Unchecked servers with unresolved issues do not block the import.
3. For servers, click **Import settings**. Mark the servers to edit on the left, then choose groups or individual fields and click **Apply**. For example, clear **All terminal appearance settings** to omit fonts, styles and colors together. To change one server, open **Details > Import settings**. Unchecked fields use defaults. Editing fields leaves the server selection intact.
4. If a name is taken, open **Details** and check **Destination folder**. Enter a name unused by saved or checked entries of the same kind in that folder and click **Rename**, or choose **Skip**. Existing entries stay intact. Commands with the same name and text in the same folder are kept only once.
5. For an unknown SSH sign-in method, open **Details** and choose **Sign in with** for that server. After renaming, the same dialog stays open if a method is still required. To assign an agent or an Itinavis key in bulk, use **For selected SSH sessions**. With **Show issues** active, this affects only checked sessions with issues. Uncheck any sessions to leave out.
6. Open **Import report** to verify selected servers, command paths and settings. **Server issues** lists affected servers and the reasons. The report counts unsupported fields and manual exclusions separately for checked servers, including flags set to zero.
7. Close the report and click **Import selected**. Verify the new names and folders in **Server list** and **Saved commands**. Select a command and click **Show command text** to check line breaks. Importing opens no connections and runs no commands. Undoing the server import keeps the commands.

A username in the session takes precedence over a unique named credential. If neither supplies one, the username stays empty and sign-in uses the current OS account. Edit the server profile to override it.

To reuse a terminal profile from an XML file with named profiles and individual settings, follow these steps.

1. Open the file under **Import** and check the sessions. Review the profile names in **Details**.
2. Keep the desired appearance fields under **Import settings**, click **Apply**, then **Import selected**.
3. In **Settings > Application > Terminal > Terminal profiles**, check for a single copy of each fully selected profile. A different existing profile with the same name is preserved and the new copy gets a numbered suffix. A partial appearance selection uses **Individual overrides** so omitted fields continue to inherit defaults. Manual values also stay individual, even if they look identical.
4. To share the copy with another SSH server, open **Profile > Terminal profiles**, select its name, click **Apply** and **Save**. Open a new connection to check the appearance.

[↑ Tasks](#tasks)

### Override terminal settings for a server

In the SSH profile editor, open [Terminal profiles](#terminal-profiles) or expand **Individual overrides**. Set the text, background and 16 ANSI colors or copy them from another profile. **Save scheme as** saves these colors immediately. Apply, replace or delete a named copy under **My schemes**. Changing the library leaves previously applied colors intact.

You can remap individual function and navigation keys, Backspace, Delete, Tab and Escape. XML import accepts recognized keyboard layouts and simple named key pairs. Scripts, arbitrary strings and unsupported bindings stay out of the profile. **Offer recording** adds a text or raw output recording option to the SSH tab. Confirm and choose a new file to start. Imported log paths are ignored. Output can include sensitive text echoed by the server.

Set the connection timeout and keepalive interval in seconds. A zero interval disables keepalive. The missed reply limit accepts 0 to 255, with 0 for no limit. Direct connections support IPv4 or IPv6 selection and TCP_NODELAY. Delayed compression requires server support. For a group edit, mark only the fields to change and check the preview before saving.

[↑ Tasks](#tasks)

### Request sudo in SFTP

For administrative work, select **sudo** in an SFTP tab and confirm. The server must allow the account to run the system `sftp-server` as root through sudo without a terminal. If sudo requests a password, Itinavis asks for it once and does not save it. Cancelling leaves the original tab unchanged. A successful request opens a separate red **SUDO** tab. Click **SUDO** to return to ordinary access. Itinavis does not restore sudo access on restart.

An SSH or SFTP session signed in directly as `root` has a red **ROOT** badge. To switch to an ordinary account, connect with that account. The badge reflects the SSH login and does not track user changes made inside a shell.

[↑ Tasks](#tasks)

### Store keys in Itinavis

**Itinavis keys** in **Manage** and in the editor stores up to 64 encrypted copies of selected OpenSSH private keys (64 KiB each) in `ssh-identities.vault`. Each copy has a master password of at least eight characters. Its name and public fingerprint remain visible. Keep the original file safe. Unlocking a copy with its master password is a separate step, even when the key passphrase is saved. Select **Use key** and save the profile. Remove references from saved profiles before deleting a copy. To keep the key outside the workspace, choose the system agent. Terminal settings allow an initial grid and a scrollback limit of 0 to 10,000 lines. The grid follows the pane size after opening.

Use `/` to nest groups. Change a profile's group to move it. Names can repeat across groups. Choose manual or alphabetical order. Select multiple profiles to open them in tabs or preview changes to just the checked fields. Each connection requests its own credentials. Removing a saved profile leaves active connections open.

`ssh-profiles.json` stores connection settings and key paths. Passwords, passphrases and private key contents stay out of this file. **Folder bookmarks** (Ctrl+D) are shared across local panes. Saved SFTP bookmarks in `bookmarks.json` follow the profile ID, host, port and user. Existing entries migrate on upgrade. Renaming or moving a profile preserves bookmarks. Changing the server or account keeps the old bookmarks separate. Without a saved profile, bookmarks last only for the session.

[↑ Tasks](#tasks)

### SSH agent and Git on Windows

Itinavis can remember a passphrase even when `ssh` or `git pull` still asks for it. To share the key with other programs, add it to the [Windows OpenSSH agent](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_keymanagement). Windows disables the `ssh-agent` service by default.

1. Open **Windows PowerShell as administrator** and check whether [OpenSSH Client](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_install_firstuse) is installed. Only the client is needed.

   ```powershell
   Get-WindowsCapability -Online -Name OpenSSH.Client~~~~0.0.1.0
   ```

2. If `State` is `Installed`, skip to step 3. If it is `NotPresent`, install the client. If Windows requests a restart, restart and reopen PowerShell as administrator.

   ```powershell
   Add-WindowsCapability -Online -Name OpenSSH.Client~~~~0.0.1.0
   ```

3. In the same window, enable automatic startup and start the agent. Check that the last command shows `Running` and `Automatic`.

   ```powershell
   Set-Service -Name ssh-agent -StartupType Automatic
   Start-Service -Name ssh-agent
   Get-Service -Name ssh-agent | Select-Object Status, StartType
   ```

4. Close the administrator window. Open **regular PowerShell** under the same Windows account you use for Itinavis. Git's bundled SSH client may use a different agent. [Configure Git for Windows to use the system SSH client](https://docs.github.com/en/authentication/connecting-to-github-with-ssh/generating-a-new-ssh-key-and-adding-it-to-the-ssh-agent?platform=windows). The `--global` option sets the default for all your repositories. For just one repository, run the command in its directory without `--global`.

   ```powershell
   git config --global core.sshCommand "C:/Windows/System32/OpenSSH/ssh.exe"
   ```

5. In Itinavis, open a **new SSH connection** using the same key as Git. When **Add this key to the OpenSSH agent?** appears, verify the fingerprint and click **Add key**. If the agent already holds the key, Itinavis skips the prompt.
6. In regular PowerShell, check that the Windows agent lists the same fingerprint. Run the second command in a repository whose `origin` uses SSH. It should print a commit hash and `HEAD` without prompting for the key passphrase or changing local files.

   ```powershell
   & "$env:WINDIR\System32\OpenSSH\ssh-add.exe" -l
   git ls-remote origin HEAD
   ```

[↑ Tasks](#tasks)

### Port forwarding

In the server editor, go to the **Profile** tab. Under **SSH connection**, find **Port forwarding** and click **Add rule**.

- **On computer** sets up local TCP forwarding. Enter the listening port on your computer and the destination host and port as seen from the server.
- **On server** sets up reverse TCP forwarding. Enter the listening port on the server and the destination host and port as seen from your computer.
- **SOCKS5** creates a local proxy. Enter only the listening port. Applications on this computer can use it without a password to make TCP connections through the SSH server. Enable it only when needed.

Itinavis requests a bind address of `127.0.0.1`. All imported rules start disabled. Enable the rules you want and save the profile. They will start automatically on the next SSH connection.

[↑ Tasks](#tasks)

## Application master password

You need write access to the workspace folder. Close other instances of Itinavis using that folder. Until you set a master password, startup works as before.

1. Open **Tools > Application master password…**. Enter at least eight characters, confirm the password and choose **Save**. Wait for confirmation that the settings are encrypted. Keep the password in a safe place. It cannot be recovered.

   ![Setting the master password for active settings](images/master-password-en.png)

2. Restart Itinavis with the same workspace. The prompt appears before servers, commands or tabs load. Enter the password and choose **Unlock** or press `Enter`. Verify that your settings are available. You can retry an incorrect password. **Cancel** closes the application.
3. To change the password, reopen **Application master password…**, enter the current password and enter the new one twice. To resume startup without a password, enter the current password and select **Remove workspace protection**. Choose **Save** and check the next startup.

   ![Removing workspace protection in the master password dialog](images/remove-master-password-en.png)

When moving the entire folder, keep `itinavis-settings.key` with the settings. The CLI prompts for the password in an interactive terminal. It refuses to open a protected workspace with redirected input. Exported files, private key copies and the system credential store use separate passwords.

[↑ Tasks](#tasks)

## Transfer settings

1. Open **Tools > Export settings…** or **Settings > Export JSON** and choose what to save. You can select the interface, startup, file panes, viewers, transfers, terminal, plugins, servers and encrypted SSH keys separately.
2. On the other computer, choose **Settings > Import JSON** and open the file. Only sections present in the file appear. Older settings files still work.
3. Choose the sections, click **Load selection**, then **Apply** or **OK**. **Cancel** discards the pending import. Restart Itinavis if you changed which plugins are enabled.

**Servers** includes groups and favorites. A profile with the same name in the same group stays unchanged. Check imported port forwarding rules and session logging before enabling them. Unknown storage providers and unavailable plugin settings are skipped.

**Encrypted SSH keys** is off by default. Select it on both computers to transfer copies stored in Itinavis. Each key keeps its original master password. Existing keys with the same name or fingerprint stay unchanged. Choose external key files again on the destination computer.

**Protect a settings file**

1. During export, check **Protect file with a password**, enter at least eight characters and confirm. Store the password separately. A plain export may expose folder paths, server addresses and usernames. Both formats exclude saved passwords, file associations and open tabs.
2. To protect an existing export or replace its password, choose **Tools > Change settings file password…**. Select the JSON file, enter the current password if protected, then enter and confirm the new password or choose **Remove password from file**. Click **Save**.
3. Reopen the file using **Settings > Import JSON**. Check that the new password opens the section list. A wrong password leaves the file and current settings intact. The password applies to the exported file only.

**Import server addresses**

1. Prepare a UTF-8 text file of up to 4 MiB, with up to 4096 SSH or SFTP addresses, one per line. Examples include `dev@host.example:2222` and `sftp://dev@host.example`. Omit passwords. Blank lines and lines starting with `#` are ignored. For a table, use the header `hostname,session_name,folder,username,port,protocol,description`. Only `hostname` is required. Separate fields with commas, semicolons or tabs.
2. Choose **Tools > Import settings from a text file…**. For an XML file choose **Tools > Import servers from XML…**.
3. Check the preview and duplicates, mark the desired rows and click **Import selected**. Verify the new profiles in **Server list**. Import does not start connections.

[↑ Tasks](#tasks)

## Import settings

Enable the **import** plugin and prepare a copy of the source file.

1. Open **View > Settings > Import settings** (on macOS, **Itinavis > Import settings**).
2. Choose **Open INI file…** for `wincmd.ini`, **SecureCRT / SecureFX XML…** for servers, commands and terminal settings, or **Import sessions.toml…** for saved server profiles.
3. Check that the INI wizard or the corresponding import preview opens. Review the selected entries before applying changes.

![Import settings with separate INI, SecureCRT / SecureFX XML and sessions.toml choices](images/import-settings-en.png)

*Choose the entry that matches the source file format.*

For INI files on Windows you can enter `%APPDATA%\GHISLER\wincmd.ini` directly. Choose the file and encoding, then select **Read**. Select sections and compare the current and proposed settings in the two sample panes. Review unsupported entries and choose a substitute for any missing font. External sections require a separate file selection and read.

**Apply** saves a backup and updates display settings, column sets and tab records. Use **View > Settings > Undo last import** (on macOS, **Itinavis > Undo last import**) to restore the previous settings in those areas. Existing tabs stay open. To open available local folders, return to the wizard and select **Open saved local tabs**. Unavailable and network paths stay as records. On Windows, batch opening also skips removable drives and paths with reparse points, including directory links. Import never runs commands, loads plugins, connects to a server or changes F2. It leaves the source file untouched.

[↑ Tasks](#tasks)

## SSH terminal

**Settings > Application > Terminal > Terminal profiles > Font** lists installed monospaced fonts. The system default is Consolas on Windows, Menlo on macOS and monospace on Linux. An SSH profile can override it. A missing or proportional font falls back to the system default, including after import.

Local and SSH terminals play the system sound when a program sends a bell. If the terminal rings again during playback, the sound restarts immediately. In **Settings > Application > Terminal > Scrolling and sound**, use **Test sound** to listen or clear **Play the system sound for the terminal bell** to turn it off. To mute just one tab, right-click the terminal and choose **Mute sound for this tab**. On Linux, playback uses the desktop sound theme and `canberra-gtk-play`, `paplay` or `pw-play`.

[Scroll up](#terminal-input-and-scrolling) to read previous lines. As output arrives, **New output ↓** takes you back to the latest line.

[↑ Tasks](#tasks)

### Create or edit a saved command

1. In **Settings > Toolbars**, enable **Show sidebar** and click **OK**.
2. Open **Saved commands** below **Server list** in the sidebar. The list is available even after you close the last tab. In a narrow sidebar the title shortens to **Commands**. You can pin this list, the server list or both.
3. Click **New** (the plus in the header) or right-click a command and choose **Edit**. In the dialog, enter a **Folder/Name** like `Git/Status`. Use additional slashes for nested folders or just a name to keep the command at the top level.
4. In **Command**, place the cursor where a value belongs and click **Insert `{{value}}`**. For example, enter `git -C "{{value}}" status` and `git -C "{{value}}" diff --stat` on separate lines. Under **Label above the `{{value}}` field at run time (optional)**, enter `Folder path`. When you run the command, the label reads `Folder path {{value}}`. Leave it blank to use `Value {{value}}`.
5. Choose **SH**, **Bash**, **CMD**, **PowerShell** or **Plain text** under **Syntax highlighting**. This changes the editor colors. The recipient determines which shell runs the command.
6. Click **Save** and confirm if replacing a different entry. The dialog closes. Find the command in the list and click **Show command text** (the eye icon) to check it. To remove an entry, right-click it, choose **Delete** and confirm. Commands are stored in plain text. Keep secrets out of them.

![Inserting a variable and setting its label in the Git/Status editor](images/command-editor-en.png)

*The variable label tells the operator what to enter.*

[↑ Tasks](#tasks)

### Configure a saved string

1. To send text without an automatic Enter, choose **Function > Send string** in the editor. **Run command** keeps backslashes literal. **Clear text** empties the editor.
2. Try `a\pb` in a test terminal. You should see `a`, then `b` one second later. Use `\r` for carriage return, `\n` for line feed, `\\` for a backslash, `\t` for Tab, `\e` for Escape and `\b` for Backspace. Check the clipboard before using `\v`. Its text goes to every selected recipient.
3. Set **Description** and **Icon color**. Enable **Hide tooltip** if needed. Save and check the button in the list and on the toolbar.

### Organize saved commands

1. In the saved command list, choose **New folder…** (Ctrl+Alt+F). To rename a command or folder, click its selected name again or press F2. Enter accepts the edit and Esc cancels it.
2. Drag a command or folder and watch for the highlighted folder or insertion line. Dragging always moves the entry. For a copy, use **Copy** (Ctrl+C), select a folder and choose **Paste** (Ctrl+V). **Cut** (Ctrl+X) moves it when pasted.
3. Under the search field, click the current order next to **Show selection checkboxes**. A narrow sidebar shows an icon with a tooltip. Choose **By name**, **Logical** (2 before 10) or **Manual** to arrange rows yourself.
4. Open **Command actions > Order** and check that the same mode is marked. The order of commands and folders survives a restart independently of the server list. Choose **Reset to alphabetical order** in either menu to clear the manual arrangement and check the names in each folder.

[↑ Tasks](#tasks)

### Run and pin a command

1. Open a terminal and check **Recipients**. Click a command once to select it. Click **Run** or double-click the command. If it contains `{{value}}`, enter the value in the dialog and click **Run**. The value replaces every `{{value}}` literally. **Cancel** closes the dialog without sending.
2. For multiple terminals, check the names and click **Run** or **Cancel**. Delivery follows the order set on the command bar. Check the output in the chosen tabs. The existing draft stays intact. To disable the prompt, tick **Don't ask again** and confirm the run. Restore it under **Settings > Tabs and shortcuts > Confirmations**.
3. Right-click a saved command and choose **Pin to top toolbar**. A run button appears to the left of the divider next to Search. Only names shared by several pinned commands show their folder paths. Scroll with the wheel or drag the scrollbar below the buttons. Right-click a button for the same menu as in the list. To remove the button, choose **Unpin from top toolbar** in the same menu.
4. In a local file tab the command runs in the current folder. In SFTP, review the command in the linked SSH terminal's draft. To use quick view, select a file and click the eye to the right of Search. Click it again to close the preview.

To target specific terminals, right-click the command and choose **Send to**. Select **Active session** (Enter), **All sessions** (Shift+Enter), **Visible sessions** or **Selected tab groups…**. Check the recipients before confirming.

![Selected Git/Status command with preview, edit and run controls](images/saved-commands-en.png)

*Review the selected command in the preview before running it.*

![Run dialog showing the Folder path label and variable](images/command-value-en.png)

*Enter the folder path requested by the saved command.*

[↑ Tasks](#tasks)

### Find a command and insert it into a draft

1. Open a folder or terminal with an editable command field. Turn off **Direct input** if it is active.
2. In **Saved commands**, expand a folder with its arrow or use **Search by name or text**. A search for `Status` shows the folder of each match, even in collapsed folders. Select `Git/Status` and clear the search. Check that the same command is selected in its folder.
3. To review the command, click **Show command text** next to its name. Scroll the text below the tree. Click the eye again to hide it.
4. Right-click the command and choose **Insert into draft**. If the dialog opens, enter a value such as `./project` and click **Insert into draft**. Check the text, indentation, line breaks and recipients before sending. Insertion alone leaves the command unsent.

Scroll the list with the wheel, trackpad or scrollbar. The search field and buttons stay in place. **Refresh** reloads saved commands and returns to the top. Click a sidebar button again to hide just its list.

1. Open a terminal session and keep it active. Select one command in **Saved commands**.
2. Click **Send command**. If prompted for a parameter, enter a value and confirm.
3. Check the result in the active terminal. Other recipients marked for broadcast receive nothing. The button is disabled if no terminal is available or multiple commands are checked.

[↑ Tasks](#tasks)

### Delete several saved commands

1. With at least two entries in **Saved commands**, click one command. Check that the count reads **Selected · 1**. Ctrl-click another command to add it or Shift-click to select the visible range. Right-clicking keeps the selection. A single left click selects just that command. Use **Show selection checkboxes** to check individual commands or whole folders.
2. Click **Select all** above the list, even when checkboxes are hidden. During a search, this button and the header checkbox select all matches, including those in collapsed folders. Earlier selections outside the search remain checked. Use **Clear all** to start over.
3. Check the count above the tree. Click the trash button or press **Delete** with the list focused. Review all folder paths and click **Delete** once. Clear the search and check that only the listed commands disappeared. The draft and terminal output stay unchanged.

To keep the commands and put them on the toolbar, use **Pin to top toolbar** next to the pencil above the tree. When all checked commands are pinned, the same button offers **Unpin from top toolbar**.

![Two servers and two saved commands checked, with counts and actions above each tree](images/sidebar-selection-en.png)

*Each tree has its own count and actions for the checked rows.*

[↑ Tasks](#tasks)

### Review commands from a TOML file

1. In **Saved commands**, click **Open TOML** (the arrow entering a file in the header) and select a copy of `sessions.toml` that contains commands.
2. Select a temporary entry marked **TOML** and click **Show command text**. Opening the file leaves saved commands unchanged.
3. To keep this command, right-click it and choose **Edit**, check the name and click **Save**. Confirm any replacement. Check that the saved copy appears without the **TOML** mark. Repeat for each command you want to keep.

[↑ Tasks](#tasks)

### Capture terminal output

The terminal menu can save the selection or screen as text. The optional HEX/ASCII viewer records the latest 8 KiB of incoming bytes after confirmation. Pausing holds a separate snapshot. Closing the viewer or locking the terminal clears the buffers.

**Ctrl+Shift+B** copies a rectangular block of terminal cells. The terminal menu can also preserve screen line breaks. For command-line work, see [interactive SFTP and the JSON Lines API](../crates/itinavis-cli/README.md).

**Tools > Terminal profiles** (Ctrl+Shift+P) opens the [profile editor](#terminal-profiles). Follow the application theme or choose a separate palette. With a terminal active, **Apply** changes that session. Check **Also use for new sessions** to make it the default. From a local pane the choice applies to future sessions.

[↑ Tasks](#tasks)

### Switch between SSH and SFTP in the same folder

Open the shell directory in SFTP, then change the shell directory from the file pane. Use the [middle server button](#open-a-server-with-one-click) to open both views. The example uses a Bash prompt that reports its directory via OSC 7 and an SFTP account with access to the same paths.

1. In SSH, change into a subfolder such as `archive`.
2. In the terminal header, click **Show in files** (the open folder).
3. Check that the SFTP path now ends in `archive`.
4. In SFTP, press **Backspace** to open the parent folder.
5. Click **cd** in the SFTP header or **cd to pane folder** in the terminal header.
6. Review the proposed command at an empty shell prompt.
7. Click **Send command**.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="images/linked-en.png">
  <img src="images/linked-demo-en.png" alt="Opening the SSH folder in SFTP and confirming a directory change in the other direction">
</picture>

*The SFTP pane first follows SSH into `archive`. After the confirmed `cd`, the prompt and the SFTP path both show `/srv/en/releases`.*

[↑ Tasks](#tasks)

### Open another session on the same connection

Use the tab menu to open an independent terminal on the same SSH connection. Each terminal has its own shell. Switching tabs does not send shell commands. The confirmation lists only the tabs that will close. Transfers continue in the background while Itinavis is open.

- Press **Ctrl+Shift+Enter** in the terminal (**⇧⌘↩** on macOS) to expand it or restore the previous layout without restarting the shell.
- **Show in files** (Ctrl+Shift+H, **⇧⌘F** on Mac) opens the shell’s folder in a linked file tab. Enable folder reporting in PowerShell options or use an OSC 7 prompt. Without a reported path, review the suggested command and send it only at an empty prompt in a compatible shell.
- When the linked file pane is out of view, click the split pane icon **Show files next to the terminal**. This works even when the shell has not reported its path.
- **cd to pane folder** changes the terminal’s directory after confirmation. In a narrow terminal, hover over the open folder and prompt icons to read their tooltips. You can also click **cd** in the file pane or right-click its tab and choose **Go to this folder in the terminal**. Itinavis switches to the linked shell or opens an SSH terminal on the same SFTP connection. Review the command and send it only at an empty prompt.
- Paste into the terminal with **Ctrl+Shift+V** or **Shift+Insert** on Windows and Linux, **⌘V** on macOS, or **Paste** in the context menu. **Ctrl+V** goes to the shell. A single line is pasted directly. A line break, including one at the end, opens an editable preview. **Paste** starts focused, so Enter confirms immediately. Click the text to edit it or press Esc to cancel.
- Ctrl+Shift+Up (**⇧⌘↑** on Mac) returns focus to files. While the terminal has focus it receives normal function keys.

[↑ Tasks](#tasks)

## Viewers and analysis

The text preview detects source code by file name, path and script header. Examples include C++, Go, Python, CSS, shell startup files such as `.bashrc`, SSH keys and `.ssh/config`. The viewer and editor highlight Dockerfile instructions in `Dockerfile`, `Containerfile` and variants such as `Dockerfile.dev` and `linux.Dockerfile`. Click the language button to toggle highlighting without changing the file.

Up to four SDK preview helpers can run at once. Moving the cursor cancels the previous helper. If it fails or exceeds its limits, the pane shows the built-in preview using the bytes already read. To update a plugin, close its preview, install the new executable, update the path in `viewers.conf` and retry F3. To remove it, delete the association and then its executable.

[↑ Tasks](#tasks)

### Preview files over SFTP

Read two remote files in place. [Open SFTP](#open-a-server-with-one-click) with read access to two small text files.

1. Select the first file.
2. Press **Ctrl+Q**.
3. Select the next file in the list.
4. Press **Esc**.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="images/preview-en.png">
  <img src="images/preview-demo-en.png" alt="Quick preview follows the selected SFTP file">
</picture>

*The preview changes from the release checklist to the build status. Closing it restores the original pane layout.*

[↑ Tasks](#tasks)

### Preview a file

1. Select a file and click the eye (**Quick view**) or press **Ctrl+Q**. **F3** uses the same pane if no external viewer matches in `viewers.conf`.
2. In a wide window the preview fills the opposite column. In a tall window it fills the opposite row. Offset dividers temporarily line up with the source pane. If there is no pane opposite, the preview takes half the workspace.
3. Move through the list to update the preview without launching external programs. Press **Esc** to restore the panes. Check that the divider positions, tabs and file selection are intact.

On a folder, Ctrl+Q shows the scan status. Choose **Calculate size** to start without marking it. The list, preview and size map reuse the same scan. Moving the cursor alone never starts a recursive scan.

The built-in viewer shows the first 16 KiB of text or hex. It highlights source code without an extra plugin. The `viewer-image` plugin detects PNG, JPEG, GIF, WebP, BMP, ICO and TIFF by file signature and shows a still frame. If the extension disagrees with the detected format, the viewer shows both beside the image dimensions. On Windows, `viewer-pdf` shows PDF files with previous and next page buttons. Use **100%** for the rendered pixels and **Fit** to see the whole image or page. For a password-protected PDF, open your PDF reader. For transparent images choose a checkerboard, white, black or a custom background. `viewer-svg` renders static UTF-8 SVG up to 4 MiB and switches between the XML and picture. You can preview an unsaved SVG in the editor. The preview renders at up to 2048 pixels on the longer side. **100%** uses the original document dimensions. SVG previews support embedded PNG, JPEG, GIF and WebP images, including `<pattern>` fills. The viewer limits bitmap and pattern sizes, skips nested SVG images and never loads images from disk or the network.

[↑ Tasks](#tasks)

### Inspect structured text

1. Select a text file and press **F3**. Wait for the text to appear.
2. Choose **Edit > Find** or press **Ctrl+F** (**⌘F** on Mac). In **Formatted** mode, search uses the rows that pass the tree filter.
3. Enter a word from the file. Check the highlighted match and count. Press **Esc** to return to the original view. **Edit > Replace** is disabled in the viewer.

The `viewer-markdown`, `viewer-json`, `viewer-toml` and `viewer-yaml` plugins each support **Source**, **Formatted** and **Side by side** modes. Use the outline or filter, collapse a subtree, copy a path or click a row to locate its source. For larger text files, **Load source** requests up to 256 KiB. When a plugin is missing or a document is incomplete or invalid, the source stays visible. Under **Settings > Tools > Viewer**, select the extensions, names, order, local or remote scope and default view. `*` is the fallback for any text. F4 edits the original.

YAML opens as source by default. The viewer remembers the last mode separately for each file type. To return to fixed defaults, turn off mode memory in viewer settings.

`viewer-web` formats minified JS and CSS up to 4 MiB. Opening `index.js` automatically selects `index.js.map` in the same folder, even if a comment names another map. The same rule applies to CSS. The map opens as one read-only view. A unique matching filename within `sourcesContent` takes priority. Otherwise the viewer displays the embedded sources together, separated by filename. The other view buttons return to the generated file. Maps must include embedded text and fit within 8 MiB. Remote maps respect the download confirmation threshold. The viewer never fetches source URLs.

[↑ Tasks](#tasks)

### Control remote downloads

Set the automatic remote download threshold under **Settings > Tools > Viewer**. By default previews up to and including 64 MiB open automatically. Larger downloads require approval. Choose binary or decimal units, bytes or bits in the same section. Decoder limits still apply. Raster images allow up to 256 MiB of input, 16,777,216 pixels and 16,384 pixels per side. PDF page changes reuse the download.

Open **Settings > Tools > F3 associations**. Add comma-separated extensions, select an external program or a v1, v2 or v3 plugin, and enter its absolute path or a portable SDK path under `plugins/`. Reorder or disable rules as needed. **Apply** or **OK** saves the rules in `viewers.conf` with the other settings. F3 uses the first enabled match when external associations are on. Otherwise it opens the built-in viewer.

```ini
pdf,djvu=C:\Viewers\reader.wlx64
log=C:\Viewers\text.exe
```

Use only trusted programs and plugins. An ordinary external viewer receives the path as its sole argument. On Windows, Itinavis checks that a WLX plugin matches the application's processor architecture before downloading a remote file. The plugin runs in a separate process without sandboxing. External viewers read remote files from temporary copies. Keep the viewer process open while reading. When it exits, the temporary copy and any edits are discarded.

[↑ Tasks](#tasks)

### Try a viewer plugin

Standalone viewer examples live under `sdk/examples/outline` and `sdk/examples/table` for testing the F3 protocol. The following `viewers.conf` rule is for a manually installed Outline example.

```ini
md,markdown=itinavis-viewer-v1|plugins/itinavis-outline/itinavis-outline
```

The [viewer SDK](../sdk/itinavis-viewer-sdk/README.md) accepts a temporary copy of the first 16 KiB, including for remote files. The host allows five seconds for the reply and accepts up to 64 KiB of UTF-8 output. It rejects unknown protocol versions before launching the program. The process runs with your permissions.

For structured previews use `itinavis-viewer-v2` in the same association and implement `run_blocks` in the SDK. It accepts up to 1,024 single-line headings, paragraphs, code blocks or quotes with one-based source line ranges. The size and time limits also apply to this protocol. Existing `itinavis-viewer-v1` plugins continue to return plain text.

Use the [viewer SDK](../sdk/itinavis-viewer-sdk/README.md) to map extensions to a built-in language using a manifest. A plugin can also use `itinavis-viewer-v3` to select a language for the current text or mark tokens with roles such as keywords, comments or strings. The viewer applies the current theme.

[↑ Tasks](#tasks)

### Map disk usage

**From a folder size to a map.** With the default settings, select a folder and press Space for a fast total. Itinavis keeps only the summary for this operation. With the analysis plugin installed, press Ctrl+Shift+S and choose **Analyze selected folder** or **Analyze current folder**. The first detailed scan builds the tree. A completed map can also supply totals. Use **Recalculate** to refresh a map after external changes.

The map has its own file list. The progress line shows bytes, file and folder counts and elapsed time. Each folder keeps its share of the total area, with its contents drawn inside in proportion to their logical sizes. Up to 24 items appear individually at the top level. Small items count toward **Other items** in their folder. **Unaccounted** represents bytes missing from a partial breakdown. The results also populate the pane's size column for sorting and searching.

Hover for the path, bytes and shares of the parent folder and the entire map. Select a row with Up or Down. Double-click a folder, press Enter or Right to zoom in. Left or Backspace returns to the previous area. Adjust **Visible levels** from 1 to 8 without rescanning. The file pane stays in place until you choose **Show in folder**.

If a scan is incomplete, click **Skipped** or press Ctrl+Shift+E for the skipped count and up to 32 path errors from the built-in analyzer. An external analyzer may report only the count.

The built-in analyzer skips links, counts hard links by name and reports incomplete results. A trusted local map provider can use the `size-map` adapter or the `ITINAVIS_SIZE_ANALYZER` override. The [plugin guide](../PLUGINS.md) explains the CSV export. Remote folders use the built-in analyzer.

Include each file and directory with its parent and the root. Rows may be out of order. Duplicate paths, missing parents, paths outside the root and contradictory totals invalidate the report.

[↑ Tasks](#tasks)
