English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

| Series | Focus | Releases |
| --- | --- | --- |
| 0.4.x | Input, system integration and file tools | [0.4.4](#044---keyboard-and-scrolling-fixes) **CHECKING** · [0.4.5](#045---system-integration) · [0.4.6](#046---confirmation-and-terminal-settings) · [0.4.7](#047---editor-and-disk-usage-improvements) |
| 0.5.x | Workspace, connections and installation | [0.5.0](#050---workspace-layout) · [0.5.1](#051---server-management) · [0.5.2](#052---terminal-controls) · [0.5.3](#053---documentation-and-screenshots) · [0.5.4](#054---application-installation) |
| 0.6.x | Distribution and updates | [0.6.0](#060---in-app-updates) · [0.6.1](#061---update-channels) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.4.4 - Keyboard and scrolling fixes

**CHECKING**

### Moving the cursor by word in the terminal on macOS

**CHECKING**

When a local or SSH terminal has focus, send `Option+←` and `Option+→` to the shell for word movement and `Command+←` and `Command+→` for line movement. Preserve Windows and Linux shortcuts.

**Verification.** Type `echo one two three` without pressing `Enter`. Start inside `two` for each shortcut. The shell determines word boundaries. The command text must stay intact.

- [x] Windows - in 0.4.4 with simulated macOS keys, Bash moved to both ends of the word and line in a local PTY and over SSH. GPUI tests preserved Windows and Linux key sequences.
- [x] Linux - in 0.4.4 on X11 (Xvfb), `Ctrl+←` and `Ctrl+→` reached the boundaries of `two` in local Bash and over SSH. `Home` and `End` reached the ends of the command. The text stayed intact.
- [x] macOS - in 0.4.4 at `ec3aa20`, simulated shortcuts in zsh and Bash gave the same results locally and over OpenSSH. `Option+←` reached the start of `two`. `Option+→` reached the start of `three` in zsh and the end of `two` in Bash. Command arrows matched `Ctrl+A` and `Ctrl+E`. The text stayed intact.
- [x] macOS - with a physical keyboard, repeat the four shortcuts in local and SSH shells. Check word movement against the shell's bindings and line movement against `Ctrl+A` and `Ctrl+E`.

### Terminal scroll speed on macOS, Windows and Linux

**CHECKING**

A short trackpad gesture could skip several screens because every event moved three lines. Use the distance and momentum reported by the platform. Convert pixels using the displayed line height and accumulate partial lines separately for each terminal.

Under **Settings > Terminal > Scrollback speed**, select **System** or **Manual**. Show the slider value beside it (10% to 300%, with 100% matching system speed). Apply changes to open and new terminals without changing the history limit.

**Verification.** Compare local and SSH sessions with the system terminal at the same line height. Wait for the prompt after printing 200 numbered lines. Slow gestures should allow single-line movement and fast gestures should cover several screens. Compare the distance and stopping time in both directions. Repeat from the same line at different speeds, then restore **System**.

- [x] Windows - in 0.4.4, a four-line event moved both local and SSH history by 3 lines at 75%, 7 at 175% and 4 after restoring **System**. Two half-line pixel events moved one line.
- [x] Windows - in 0.4.4 in English and Russian, dragging the thumb changed 100% to 180% and the right arrow raised it to 181%. The saved 50% value survived a restart. Choosing **System** hid the slider.
- [x] Windows - in 0.4.4 with three lines per notch, 40 single-unit wheel events moved one line and 120 moved three in both directions. At 10%, ten one-line events moved one line.
- [x] Windows - in 0.4.4 at `82df7ea`, `./testing/docker/Test-OpenSSH.ps1 -WithUI` replayed input after 200 lines in PowerShell (ConPTY) and SSH. Two wheel notches moved 6, 3, 9 and 6 lines at system speed, 50%, 150% and after reset. With a 20 px line height, slow and fast gestures moved 1 and 64 lines at system speed. The view stayed still for one simulated second after momentum ended and returned to the original line on reversal.
- [x] Windows - the physical wheel check in local PowerShell and over SSH was marked complete in `bc79d4d`. The [physical trackpad comparison](#terminal-scrolling-on-windows-trackpads) remains a possible issue.
- [x] macOS - in 0.4.4 at `ec3aa20`, two simulated three-line wheel events moved history in zsh and Bash locally and over SSH by 6, 3, 9 and 6 lines at system speed, 50%, 150% and after reset. With a 20 px line height, slow and fast GPUI gestures moved 1 and 64 lines at system speed. The view stayed still for one simulated second after momentum ended. Reversing direction restored the original line.
- [x] macOS - in the 0.4.4 window, dragging the slider changed 100% to 50%. The right arrow raised it to 51%. The saved 50% value appeared in both Russian and English. Selecting **System** hid the slider. In an open zsh session, the same simulated scroll moved 35 lines at system speed, 17 at 50% and 35 after reset.
- [x] macOS - after `seq 1 200`, compare a physical wheel and trackpad with Terminal at the same line height, locally and over SSH. Check distance and momentum in both directions at 50%, 150% and after restoring **System**.
- [x] Linux - in 0.4.4 at `bc79d4d` on X11 (Xvfb), two simulated wheel notches moved local Bash and SSH history by 6 lines at system speed, 3 at 50%, 9 at 150% and 6 after reset. Reversing direction restored the original line. See [the comparison with xterm and the remaining trackpad risk](#terminal-scrolling-on-linux).
- [x] Linux - in 0.4.4, simulated GPUI gestures with a 20 px line height moved both sessions by 1 line for a slow gesture and 64 for a fast one at system speed. The view stayed still for one simulated second after momentum ended. The reverse gesture restored the original line.
- [x] Windows and Linux - repeated the local and SSH checks with GPUI Fast 0.1.24. Two wheel notches still moved 6, 3, 9 and 6 lines at system speed, 50%, 150% and after reset. The page scroll test converted a quarter page to 6.25 lines in a 25-row terminal.

### Mouse wheel and trackpad input in terminal applications

**CHECKING**

Route vertical scrolling by terminal mode without checking the name of the running program.

| Terminal mode | Expected behavior |
| --- | --- |
| The application has requested mouse events | Forward wheel events to the application without also sending arrow keys. |
| Alternate screen without mouse reporting | Send `↑` or `↓` according to the scroll direction. Leave terminal history in place. |
| Normal screen without mouse reporting | Scroll terminal history without sending keystrokes to the shell. |

**Verification.** In local and SSH terminals, scroll both ways in a multiline file in `nano` on the alternate screen with mouse reporting off. In `htop` enable mouse reporting. Return to the shell and scroll with a partially typed command.

- [x] Windows - in 0.4.4, GPUI wheel events through a local PTY and OpenSSH to a test container moved the cursor both ways in `nano`, changed and restored the selected process in `htop` and left the command intact. The mouse protocol test recorded one report and no arrows per event.
- [x] macOS - in 0.4.4 at `ec3aa20`, simulated wheel and pixel events in local and OpenSSH sessions moved the cursor from line 1 to 4 and back in GNU nano 9.2. In `htop` each movement matched a single mouse report. Back at the prompt, scrolling preserved the unfinished command and cursor position.
- [ ] macOS - with a physical wheel and trackpad, check both directions in `nano`, single movement in `htop` and unchanged shell input locally and over SSH.
- [x] Linux - in 0.4.4 on X11 (Xvfb), simulated wheel input in local Bash and over SSH moved the cursor from line 1 to 4 and back in `nano`, changed and restored the selected process in `htop` and preserved a partially typed command. With mouse reporting enabled, each notch produced one report and no arrow keys.

### Powerline separators in terminal prompts

**DONE**

When the terminal font lacks Powerline separators (`U+E0B0`–`U+E0B3`), draw each separator in its cell using the prompt's colors. Preserve the command position and the original characters when copying text.

**Verification.** Use a font without Powerline glyphs. In a shell prompt with colored segments, check that each arrow joins the matching background and the command starts in the next cell.

- [x] macOS - in 0.4.4 with Menlo, all three arrows in the zsh prompt joined the colored segments in both light and dark terminals. A sample with all four separators kept the following text in its columns. `history` and the cursor appeared in the expected cells.
- [x] Windows - in 0.4.4 at `9a0a574`, PowerShell with Consolas at 150% scaling showed all four separators in light and dark terminals. The filled arrows joined their segments without gaps. `history` started in the next cell, the cursor moved to both ends of the command, and the selected text retained the original characters.
- [x] Linux - in 0.4.4 at `9a0a574` under X11 (Xvfb), Bash with the default font and Liberation Mono showed all four separators in light and dark terminals. The filled arrows joined their segments without gaps. `history` started in the next cell, `Ctrl+A` and `Ctrl+E` moved the cursor to both ends of the command, and `Ctrl+Shift+C` copied the original characters.

### Repainting the Windows file pane after startup

**DONE**

GPUI Fast 0.1.23 could lose a redraw request while the window was hidden. With GPUI Kit 1.1.0 and GPUI Fast 0.1.24, the file list and selection changes appear without resizing the window.

- [x] Windows - in 0.4.4 with Kit 1.1.0 and Fast 0.1.24, `visual_check::input::windows_repaints_file_selection_after_idle` showed the initial listing after hidden startup and repainted the selection after idle and after minimizing and restoring the window.
- [x] Windows, Linux and macOS - in 0.4.4 with Kit 1.1.0, pressing `Enter` on **Select all** toggled the checkbox without starting an export. Confirming the selection exported and imported only the chosen sections.

## 0.4.5 - System integration

### System context menus for local files and folders

**Windows 11.** With **System menu** enabled, the first right-click currently opens a square-cornered popup that Itinavis builds from at most five commands. **Show more options** already opens the classic Windows menu. Keep that behavior.

Replace the initial popup with the modern Windows 11 File Explorer context menu. A single right-click should show the native layout, the row of icons for common actions such as **Cut**, **Copy**, **Paste** and **Delete**, and the commands and shell extensions available for the selection.

**macOS.** Itinavis currently builds a short menu with **Open**, **Show in Finder**, **Copy** and **Copy Path**. Use the full system context menu for the selection, including **Share**, **Open With**, **Quick Actions** and **Services** where available.

**Verification.** On Windows 11 and macOS, compare the first menu with File Explorer or Finder for the same file, folder and multiple selection. Copy several files through the new menu and paste them into another folder. All selected files should appear there.

### System context menus for drives

In the **Choose drive** list and the sidebar, open the system context menu for a drive on a right-click or a two-finger trackpad click. Target the drive under the pointer even if the pane is showing a different drive. Keep the current folder open.

Show the full set of commands available for that drive in its current state.

| System | Menu to open |
| --- | --- |
| Windows | The File Explorer drive menu, including **Eject** when available. |
| macOS | The Finder volume menu, including **Eject** for external drives and mounted disk images. |
| Linux | The drive menu from the active desktop environment’s file manager, including the available actions to unmount, eject or safely remove the drive. |

**Verification.** On Windows, macOS and Linux, connect an external drive while a folder on the system drive is open in the pane. Compare the menus for both drives with those in the system file manager. Eject the external drive from its menu. The current folder should stay open.

### Eject button for drives and disk images on macOS

In the **Finder** and **Places** layouts, show an **Eject** button to the right of each external drive or mounted disk image in the **Locations** section of the sidebar when macOS allows ejection. The button runs the same command as the drive menu without opening the volume.

**Verification.** On a Mac, connect an external drive and mount a DMG. Use the button to eject the image. Only the image volume should disappear from the list. If macOS refuses to eject a busy external drive, show the reason and keep the drive listed.

### Trash in the drive list

Add **Trash** (**Recycle Bin** on Windows) as a separate entry directly in the local pane’s **Choose drive** list. On Windows, macOS and Linux, selecting it opens the contents of the current user’s system trash.

### Applications shortcut in the macOS DMG

Keep the Itinavis icon and the arrow pointing to the shortcut for `/Applications`. Show the standard Applications folder icon in place of the dotted square. The same DMG should display the folder name exactly as Finder shows it in any macOS interface language. Use the user's system language when the image opens. The path remains `/Applications`.

**Verification.** Open the same DMG in light and dark mode with several macOS languages, for example English, Russian and Japanese. After changing the language, remount the image and compare the shortcut label and icon with the folder in Finder. Open the shortcut and drag Itinavis onto it. The application should appear in `/Applications`.

## 0.4.6 - Confirmation and terminal settings

### Confirmations for closing a tab, closing a window and quitting

Itinavis currently asks for confirmation each time users click × on a terminal tab or close a window with active sessions. In **Settings > Tabs and shortcuts**, let users turn three prompts off and back on independently. Keep all three enabled by default.

| Setting | When it applies |
| --- | --- |
| **Confirm closing a tab** | Closing one tab. Keep the separate confirmation for closing several tabs together. |
| **Confirm closing a window** | Closing one window while other Itinavis windows remain open. |
| **Confirm quitting the application** | Closing the last window or choosing **Quit Itinavis**. Ask once when quitting, even with multiple windows open. |

Add a **Don't ask again** checkbox to each of the three dialogs. If the user ticks it and confirms the action, disable only that prompt. Keep the choice across restarts. Cancelling leaves the setting unchanged.

Preserve the protections for pinned tabs and locked terminals. Even with window or quit confirmation disabled, warn separately before discarding unsaved edits or cancelling unfinished transfers.

**Verification.** On macOS, open two windows with active SSH sessions. Disable window close confirmation and press `⌘Q`. The quit prompt should appear once. Tick the checkbox and cancel. Both windows should remain open and pressing `⌘Q` again should bring back the prompt.

### Confirming permanent deletion with the keyboard

After pressing `F8` or `Delete`, users currently have to tick a checkbox to confirm permanent deletion. Remove that requirement.

- Show the dialog by default and list the affected files and folders. Make the **Confirm** button and the warning that deletion cannot be undone prominent. Once the list is ready, focus **Confirm** so a single press of `Enter` confirms deletion. `Esc` cancels.
- Add an optional **Don't ask again for permanent deletion** checkbox, initially unchecked. Let users reach it with `Tab` and toggle it with `Space`. Save the choice only when they confirm.
- Add **Confirm permanent deletion** to **Settings > Transfers and deletion**. Selecting **Don't ask again** turns this setting off. Users can turn it off or back on in settings. Save the choice across restarts.
- When confirmation is off, skip the dialog for permanent deletion. Keep the current choice of deletion method and the preflight checks. If moving items to the trash fails, stop the operation.

**Verification.** On an SFTP server without trash support, select a disposable test file, press `F8`, tick the checkbox and press `Esc`. The file should remain and the next attempt should still prompt. Tick the checkbox again and confirm with `Enter`. After restarting Itinavis, press `F8` on another test file. It should be deleted without a prompt. Turn confirmation back on in settings and check that the prompt returns.

### Default terminal font size

On macOS, large terminal text can leave too few rows and columns visible. **Settings > Terminal** lets users choose a font, but the size control is only available in SSH settings.

- Add **Font size** next to **Terminal font**. Let users choose a size from 8 to 96 pixels, preview sample text and restore the default. Save the choice across restarts.
- Apply the size to open and new local and SSH terminals without reconnecting. An explicit size in an SSH profile takes precedence over the server list defaults, which take precedence over the application setting. Show which setting determines the size when an override applies.

### Quick font size changes in a terminal tab

Let users enlarge, reduce or reset text directly in the active terminal. Show these actions, their shortcuts and the current size in the terminal context menu. Changes apply only to that tab. Reset restores the size from the profile or settings.

| Action | macOS (proposed) | Windows and Linux (proposed) |
| --- | --- | --- |
| Increase font size | `⌘+` or `⌘=` | `Ctrl++` or `Ctrl+=` |
| Decrease font size | `⌘-` | `Ctrl+-` |
| Reset font size | `⌘⇧0` | `Ctrl+0` |
| Adjust with the mouse wheel or trackpad | Hold `⌘` and scroll | Hold `Ctrl` and scroll |

Keep `⌘0` for tab selection on macOS. Handle zoom gestures locally without sending input to the shell or scrolling terminal history. Recalculate rows and columns so the cursor and selection stay aligned with the text.

**Verification.** On macOS, open a local terminal and an SSH tab with a profile-specific size side by side. Reduce the application font size. More text should fit in the local pane while the SSH tab keeps its size. Zoom the SSH tab and reset it. The profile size should return without interrupting the session or changing the local pane.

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

### Optional Start menu shortcut

The Windows installer currently always adds Itinavis to the Start menu. Add a **Create a Start menu shortcut** checkbox next to the desktop shortcut option. Keep it checked by default and let users choose each shortcut independently. Preserve both choices during MSI upgrades.

**Verification.** For both **Just for me** and **For all users**, install Itinavis with a desktop shortcut only. Upgrading should leave the Start menu shortcut absent. Repeat with only the Start menu shortcut selected.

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

## Possible issues

### Terminal scrolling on Windows trackpads

In 0.4.4, simulated gestures passed, but no physical trackpad was available. Scroll distance and momentum may differ from Windows Terminal. If scrolling feels too fast or too slow, adjust **Settings > Terminal > Scrollback speed > Manual**.

**Verification.** Match the line height in both terminals. Run `1..200` in local PowerShell and `seq 1 200` over SSH. Compare slow and fast gestures in both directions and note when motion stops. Repeat at 50% and 150%, then restore **System** and check that the original speed returns.

### Terminal scrolling on Linux

On X11, **System** uses the distance reported by the input library. In the 0.4.4 test with 20 px lines, one wheel notch moved 3 lines in Itinavis and 5 in `xterm`. Setting **Settings > Terminal > Scrollback speed > Manual** to 167% matched `xterm` for both one notch and a burst of 20 (100 lines) locally and over SSH. Other terminals may use different defaults.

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
