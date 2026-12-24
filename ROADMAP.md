English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

| Series | Focus | Releases |
| --- | --- | --- |
| 0.5.x | Installation, updates, workspace, connections, editor and disk usage | [0.5.0](#050---installation-and-updates) **CHECKING** · [0.5.1](#051---workspace-layout) · [0.5.2](#052---server-management) · [0.5.3](#053---terminal-controls) · [0.5.4](#054---editor-and-disk-usage-improvements) · [0.5.5](#055---documentation-and-screenshots) |
| 0.6.x | Update channels and project refactoring | [0.6.0](#060---update-channels) · [0.6.1](#061---project-refactoring) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.5.0 - Installation and updates

**CHECKING**

### Windows installation scope

**DONE**

The MSI currently installs Itinavis for all users. For a new installation, start the wizard without elevation and offer two options before choosing a folder.

| Option | Administrator rights | Default folder |
| --- | --- | --- |
| **Just for me** (default) | Not required | `%LOCALAPPDATA%\Programs\Itinavis` |
| **For all users** | Required | `%ProgramFiles%\Itinavis` |

Show the rights requirement next to each option. Request elevation through Windows User Account Control (UAC) only when the user selects **For all users** and clicks **Next**. On approval, restart the wizard with administrator rights on the same screen, keeping **For all users** selected. If the user cancels the prompt, leave the original wizard open so they can choose **Just for me**.

**Verification.** On a clean system, complete the default installation without a UAC prompt. Check that only the current user sees the shortcuts. Start again on a clean system, select **For all users** and click **Next**. Cancel the prompt, then retry and approve it. Check that the wizard returns to the same screen with the selection intact and that **Next** proceeds without a second prompt. After installation, launch Itinavis from another account.

Run the 0.5.0 MSI over an existing 0.4.x installation for all users. The **Just for me** default applies only to new installations. Check that there is still one copy and that another account can launch the updated version.

- [x] Windows Sandbox - 0.5.0 quick install used the current user's Programs folder and private Start menu. An all-users 0.4.6 in a custom folder upgraded in place with one registered 0.5.0 and the same SSH and SFTP plugins. A second non-admin account ran the upgraded 0.5.1 test UI and the CLI reported 18 available modules.
- [x] Windows - in a 0.5.0 test MSI with a separate upgrade code and installation blocked, declining UAC kept the original wizard open. Approving the next prompt restored **For all users**. **Next** opened the folder and component page without another prompt.

### Windows installer

**DONE**

Give the installer a consistent Itinavis design, from the welcome screen through completion. Use the Itinavis logo, readable headings and consistent spacing. Make the primary action easy to find on each screen. Support light and dark themes and localize the installer in English and Russian.

- Offer a quick installation with recommended settings and a custom installation. Show the proposed folder and components before installation starts.
- In the custom installer, briefly describe each plugin and identify dependencies selected automatically.
- During setup explain what Windows Installer is checking, display elapsed time while waiting and show the current file and actual progress when copying.
- Include the Visual C++ runtime in the portable ZIP. In the MSI wizard, offer to install the system runtime only if it is missing.
- Offer **Launch Itinavis** on the final screen, unchecked by default. In-app updates restart automatically.
- Let MSI upgrades reuse the installation scope, folder, plugin selection and user settings without repeating the setup wizard.

**Verification.** Test quick and custom installation in both languages and themes. Install to a custom folder with a subset of plugins, then upgrade. Check the installation scope, folder, installed plugins, shortcut choice and profile after launch.

- [x] Windows Sandbox - 0.5.0 quick and custom screens in English and Russian, both themes, folder, components, progress and finish. The selected launch option started the installed executable.
- [x] Windows Sandbox - on a clean system the 0.5.0 wizard downloaded and verified Visual C++ x64. Microsoft setup completed, the offer disappeared and Finish without Launch left Itinavis closed.
- [x] Windows Sandbox - the 0.5.1 test upgrade showed elapsed time during a two-minute Windows policy check, then disk checks, removal, filenames, shortcut creation, registration and Finish. No MSI placeholders appeared.

### Optional Start menu shortcut

**DONE**

The Windows installer currently always adds Itinavis to the Start menu. Add a **Create a Start menu shortcut** checkbox next to the desktop shortcut option. Keep it checked by default and let users choose each shortcut independently. Preserve both choices during MSI upgrades.

**Verification.** For both **Just for me** and **For all users**, install Itinavis with a desktop shortcut only. Upgrading should leave the Start menu shortcut absent. Repeat with only the Start menu shortcut selected.

- [x] Windows Sandbox - a per-user 0.5.0 to 0.5.1 test upgrade kept only the desktop shortcut. A repeat per-user 0.5.0 install kept only the Start menu shortcut. The all-users 0.5.0 to 0.5.1 upgrade kept only the shared Start menu entry.
- [x] Windows Sandbox - reinstalling the all-users test MSI 0.5.1 with a new product code preserved just the public desktop shortcut, the custom folder, SSH and SFTP. Both Start menus remained empty.

### Signing the Windows installer

**DONE**

Add a Windows code signature to the MSI. Until a publicly trusted code signing certificate is available, use a self-signed Itinavis code signing certificate. Sign the MSI before calculating its SHA-256 checksum and generating the update signature. Both must cover the final file.

**Verification.** Build the MSI and open **Properties > Digital Signatures**. Check that the Itinavis signature is present and that Windows validates it on a test PC that trusts the certificate.

- [x] Windows Sandbox - 0.5.0 MSI Properties > Digital Signatures showed Itinavis and SHA-256. After trusting the test certificate only in the sandbox, Windows reported a valid signature.

### Signed builds

**CHECKING**

Publish a signature for each update package (DMG, AppImage, portable ZIP and MSI) on GitHub Releases. Before installation, verify the signature against a trusted Itinavis key. If the signature is missing or invalid, keep the current installation and explain why the update stopped.

On the publishing computer, `verify` signs all four packages in temporary storage and checks the signatures offline. Before publishing, `publish` automatically downloads the GitHub draft, verifies each signature and compares all eight files with the local copies. For MSI, verify the update signature independently of whether Windows trusts the installer certificate.

- [x] Windows, Linux and macOS - 0.5.0 packaging tests rejected missing or incorrect signatures for all four draft packages and a renamed signed MSI.
- [x] Windows, Linux and macOS - 0.5.0 packaging tests verified all four temporary signatures, rejected a missing or mismatched key and checked existing signatures with the public key alone. A corrupted DMG signature in the simulated GitHub download blocked publication.
- [ ] Release host - once the 0.5.0 tag and builds are ready, run `uv run packaging/distribute.py verify v0.5.0` and look for `4 update signatures`. During the release, confirm that `publish` verifies the GitHub draft automatically before making it public.

### Checking stable releases and confirming an update

**DONE**

Check the primary update server and [GitHub releases](https://github.com/Vitalick/itinavis/releases) in parallel at startup and through **Help > Check for updates**. Show the installed version and a permanent link to the repository in **About Itinavis**.

- Use the newest verified release. Prefer the primary server when versions match. If one source fails, use the other. Require HTTP 2xx, a nonempty stable release list, a matching package and a valid signature. On the primary server, sign the compact version and branch index and each release's metadata separately.

- Compare stable `vX.Y.Z` versions numerically across release branches and pages. Ignore drafts, prereleases, Preview, RC and unrelated names, regardless of GitHub's Latest label or publication date.
- Show what changed before installation. Display the full GitHub release description or the signed website notes in the selected language. Let the user scroll and copy the notes.
- Offer **Update to {version}** next to Search for the newest stable release. With a matching package and signature, show the same button in **About Itinavis**. Open the change list from either button. Download only after **Install and restart**. After restart, show success only when the running version matches the confirmed version.
- If the package layout changes or files are unavailable, show the version and **Open release**. Never silently substitute a different build. If the check itself fails, offer a retry and **GitHub releases**. Keep the existing installation if verification fails.

| Platform | Update method |
| --- | --- |
| macOS | On Apple silicon, download the ARM64 DMG and replace the installed `.app` bundle in place. Keep portable data beside the bundle. Back up the old embedded portable profile before moving it, without overwriting another profile. |
| Linux | Replace the current AppImage with the build for the detected architecture and preserve execute permissions. |
| Windows portable | Extract the portable ZIP and update the application files in the same folder, preserving the portable profile and user data. |
| Windows MSI | Run the MSI upgrade automatically without repeating the setup wizard. Keep the installation scope, folder, plugin selection and both shortcut preferences. Windows may request elevation for an all-users installation. |

**Verification.** For each package type, install 0.5.0 manually over the previous release, then use **Update** to install a newer test build. After restart, check the version, profile and plugin selection.

- Repeat the in-app update from fresh 0.5.0 MSI installations for **Just for me** and **For all users**. Choose a custom folder and a subset of plugins. Check that the scope, folder, plugin selection and both shortcut preferences stay the same.
- Try a package with a missing signature and one with an invalid signature. In both cases the updater must stop before replacing files and the installed version must still start.

- [x] Linux x64 - 0.4.6 to 0.5.0 AppImage, then a signed local 0.5.1 from Search and About under Xvfb. Both relaunched with mode 0751, the same profile and FTP disabled. Missing and bad signatures left the image unchanged.
- [x] Windows Sandbox - the per-user MSI update worker installed a signed local 0.5.1 over 0.5.0 and restarted in the same custom folder with 18 modules, private desktop shortcut and unchanged profile data.
- [x] Windows Sandbox - all-users 0.5.0 upgraded to a signed local 0.5.1, preserving the custom folder, 18 modules, public Start shortcut and profile. Both MSI tests invoked the update worker from the test build.
- [x] Windows Sandbox - portable 0.4.6 to 0.5.0 to 0.5.1 without a system runtime kept data and disabled FTP. Search and Help > Check for updates > Update both restarted the portable app. Missing and invalid signatures left the installation unchanged.
- [x] Windows, Linux and macOS - 0.5.0 tests selected the highest stable version across pages, skipped drafts, Preview and RC, and offered a manual link for missing, mismatched or unsigned assets. Incomplete queries did not produce an install action.
- [x] Linux x64 - the 0.5.0 AppImage showed Update to 0.5.1 for both a complete and an incomplete test release. Confirmed the repository, release and releases list URLs, recovery after a malformed response, and an unchanged image after an invalid signature.
- [x] Windows, Linux and macOS - 0.5.0 tests used two local HTTP sources. The higher signed version won, the primary server won ties, and an identical package on GitHub covered a failed download. Empty indexes, HTTP errors, missing assets and bad signatures never enabled an unverified installation.
- [x] Linux x64 - with a simulated GitHub HTTP 503 response, the 0.5.0 AppImage verified the test server's signed index and package, installed 0.5.1 from the title bar and relaunched with mode 0751 and FTP disabled.
- [x] macOS Apple Silicon - manually replacing 0.4.6 with 0.5.0 kept both tabs, the external profile and all 29 module states, including disabled FTP.
- [x] macOS Apple Silicon - in 0.5.0 installed from the DMG, Help > Check for updates reported no newer GitHub release. The accessibility tree exposed the installed version and status. No update button appeared next to Search.
- [x] macOS Apple Silicon - 0.5.0 blocked an update with a portable profile inside the app. After moving the profile outside and launching with `--workspace`, About installed a signed local 0.5.1 DMG. The same path, two tabs, marker file, plugin settings and disabled FTP survived the restart.
- [x] macOS Apple Silicon - the title bar also updated 0.5.0 to the signed local 0.5.1. The English interface, dark theme and all 29 module states persisted. Missing and invalid signatures left all 25 app files unchanged and the errors were accessible in macOS.
- [x] Windows Sandbox - in the 0.5.0 portable test build from `fb309f9`, Narrator navigated to the installed version, available update and signature error in About. The UI Automation tree exposed the complete messages.
- [x] Linux x64 - with the 0.5.0 AppImage from `fb309f9`, Orca generated speech for the installed version, the update result and the verification error in About using the live AT-SPI tree.
- [x] macOS Apple Silicon - in `4bb548f`, a portable profile inside the app blocked startup and manual checks before either server was contacted. The warning was accessible, no installation action appeared and all 25 app files were unchanged.
- [x] macOS Apple Silicon - with GitHub returning HTTP 503, `4bb548f` rejected a bad index signature and a modified DMG without changing the app. Retrying in About installed the signed test DMG over HTTPS and restarted 0.5.1 with the same external profile, both tabs and all 29 module states. The macOS accessibility tree exposed the error, progress and final status.
- [x] macOS Apple Silicon - 0.5.0 moved the embedded portable profile beside the app. The backup and migrated files matched the original. With GitHub unavailable, the signed test DMG restarted 0.5.1 with both tabs and all 29 module states unchanged. FTP was still disabled in Settings and the CLI. A conflict test preserved both profiles.
- [x] macOS Apple Silicon - in 0.5.0, scrolled the full bilingual GitHub description and cancelled without downloading the DMG. An invalid metadata signature hid the install action. With signed metadata, About showed English notes in the dark theme and Russian notes in the light theme. Confirmed from About and next to Search. Both restarts reported 0.5.1 and matched the binary in the image. A simulated version mismatch showed an error.
- [x] Windows Sandbox - in 0.5.0 test builds from `fb309f9`, checked signed website notes in English and Russian, both languages together on GitHub, and rejected invalid metadata and modified ZIP contents. Cancelling skipped the package download. Portable ZIP and per-user MSI updates restarted 0.5.1 and confirmed success. The profile, custom MSI folder, SSH and SFTP plugins and desktop-only shortcut were preserved.
- [x] Linux x64 - the 0.5.0 AppImage test build from `fb309f9` showed signed website notes in English and Russian and both languages together for GitHub. Cancellation skipped the package download. Invalid metadata blocked installation. Both sources restarted the signed 0.5.1 build with the success message, mode 0751 and unchanged profile and FTP selection.

## 0.5.1 - Workspace layout

### Pane layout and dividers

- Arrange file panes and terminals in a single grid with uniform spacing and aligned dividers. Use [GPUI Kit Grid Layout](https://gpui-kit.com/component/grid-layout/) as a reference. Panes must fill the workspace. Reject drops that would leave a gap and restore the original layout on release.
- Where four panes meet, dragging a divider should move the whole line and resize all four panes by default. Allow the lower-right pane to grow leftward or upward by dragging its left or top edge.
- Briefly hold the left mouse button before dragging to highlight and move only the divider segment between two panes. Use the same hold gesture as for the context menu in right-button selection mode. When the segment comes close to the adjoining divider, snap them back into alignment to restore the four-way junction.

### Smooth scrolling for tabs and drive tiles

- Scroll the tab strip continuously with the wheel or trackpad, like the drive strip. Avoid jumping by whole tabs. Keep selection, reordering and drop targets aligned with the visible tabs.
- Give both strips the same thin overlay scrollbar. It should grow slightly on hover without taking up layout space.
- Show a subtle shadow at each edge with more items beyond it. Hide the corresponding shadow at the start or end and both shadows when everything fits.

### System attention requests for background windows

When an event needs the user's attention while they work in another app, ask the OS to signal the relevant Itinavis window without taking keyboard focus. A file conflict waiting for a decision is one possible trigger. Respect system preferences, avoid repeated signals for the same pending event and clear the request when the window becomes active or the event is resolved.

| Platform | Expected signal |
| --- | --- |
| Windows | Flash the window's taskbar button. |
| macOS | Request a bounce of the Itinavis icon in the Dock. |
| Linux | Request attention through the desktop environment or window manager where supported. |

**Verification.** On each platform, trigger the event with Itinavis in the background. Typing should continue in the foreground app. Return to the affected window and check that the signal stops. Repeat with that window active and check that no signal is requested.

### Rectangle selection in every file view

Allow selecting a group of files and folders by dragging from empty space in a file pane. Support all views, including lists and tiles, on Windows, macOS and Linux.

- Start the rectangle only with the left mouse button on empty space. Update the selection as the rectangle grows or shrinks. On release, hide the rectangle and keep the selected items marked.
- Keep dragging files from an item and preserve the configured right-button behavior for context menus and marking.

## 0.5.2 - Server management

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

## 0.5.3 - Terminal controls

### Special symbols and emoji in the terminal

On macOS, the Itinavis shell prompt shows a boxed question mark instead of the Git branch icon before `master`. Some emoji are also missing. Check Powerline symbols, shell font icons, arrows and emoji. Use a suitable installed fallback when the selected font lacks a glyph. Keep adjacent characters aligned to the grid, the cursor in place and the original text intact when copied.

**Verification.** Open the same Git directory in Itinavis and macOS Terminal with the same shell settings, prompt theme and font. Compare the icon before `master` and the prompt separators. In local and SSH terminals, check `AB`, `A🙂B` and `A👩‍💻B` at different font sizes. Compare the copied text with the original.

### Fewer buttons in local and SSH terminals

- Remove **New tab** and **Expand terminal** from the toolbar inside each terminal. Keep **+** on the tab strip and **File > New tab**. Leave the file navigation controls in place.
- To give a terminal its own window, drag its tab outside the window or choose **Move to new window** from the tab menu. Move the running session with its scrollback intact, without restarting the shell or reconnecting over SSH.

**Verification.** With the tab strip hidden in an SSH terminal, open the new tab menu from the keyboard. Dismiss the menu, restore the panes and drag the tab outside the window. The same SSH session and its output should appear in the new window.

### Shell names in local terminal tab titles

Use the name of the shell launched for each local terminal as its default tab title. Keep custom tab titles and the numbering of tabs that run the same shell.

- On macOS and Linux, launching the shell specified by `$SHELL` can leave the tab labeled `SHELL`. Use the executable name from the path, for example `zsh` for `/bin/zsh` or `bash` for `/bin/bash`.
- On Windows, keep distinct titles such as **Windows PowerShell**, **PowerShell 7** and **CMD**.

**Verification.** On macOS or Linux, launch Itinavis with `SHELL=/bin/zsh` or `SHELL=/bin/bash` pointing to an installed shell. With no saved shell preference, open a local terminal and restore the tab after restarting Itinavis. The tab should show `zsh` or `bash` both times.

### Show the Windows shell name before launch

The **+** and **File > New tab** menus only say **Local terminal**. Show which shell will launch, using the same name as the default tab title. If the saved shell is unavailable, show the name of the shell that will open instead. Keep the shell picker available through **Ctrl+Alt+P**.

**Verification.** On Windows, use **Ctrl+Alt+P** to select **CMD**, enable **Remember the shell and emulation** and start the terminal. Check that both menus show **CMD** and that choosing it opens a **CMD** tab. Repeat with PowerShell.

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

## 0.5.4 - Editor and disk usage improvements

### Text editor toolbar

- Make the top toolbar more compact. Use familiar icons for common actions such as saving, undoing and searching. Keep short labels where an icon alone could be ambiguous. Show the command name and keyboard shortcut in each tooltip.
- Group related actions, use consistent icon sizes and spacing, and make active modes easy to spot. In narrow panes, keep frequent actions visible and move secondary commands into a **More** menu. Restore them without duplicates when the pane widens.

### Disk usage analyzer

- Choose one name for the analyzer in each language and use it in menus, tabs, the plugin list, plugin settings and the user guide. For example, the Russian interface currently uses “Анализ места” in the menu and “Использование диска” in the plugin list.
- Add **Rescan selected folders** to the context menu in the analysis results. Let users select one or more folders at any depth and rescan only those folders and their contents. Refresh the size map, file and folder counts, and totals for all parent folders up to the scan root. Keep the results for other branches and the user's place in the tree.

**Verification.** Change files in two branches, rescan those folders, then compare the counts and sizes with a full scan. On APFS, include a directory reachable through two paths and check that it still counts once.

## 0.5.5 - Documentation and screenshots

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

## 0.6.0 - Update channels

### Stable and preview updates

Let users choose an update channel in settings. The stable channel should offer only stable releases. The preview channel should also offer newer prereleases. Show the version and channel before the user starts an update.

## 0.6.1 - Project refactoring

### Review existing code against the project rules

Before starting AI agent integration in 0.7.0, review the entire workspace against [the project rules](AGENTS.md). Refactor existing code in small, testable changes that preserve behavior, settings and public contracts.

- Group each feature's OS implementations in sibling modules behind one shared Rust trait. Keep platform selection inside the feature and test the shared contract on Windows, macOS and Linux.
- Make the implementation of each UI element easy to find by name. Check that a search for the tab view leads to its renderer and that the close button's visibility flag is clearly distinct from the close action.
- Run the affected tests and compare behavior before and after each change. Record any platform checks that still need to run.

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

## Possible issues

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
