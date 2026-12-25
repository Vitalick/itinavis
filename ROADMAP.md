English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.5.x | Servers, terminals, settings, tools and documentation | [0.5.2](#052---server-management) **CHECKING** · [0.5.3](#053---terminal-controls) · [0.5.4](#054---settings-and-tools) · [0.5.5](#055---documentation-and-screenshots) |
| 0.6.x | Update channels and project refactoring | [0.6.0](#060---update-channels) · [0.6.1](#061---project-refactoring) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |
| 0.8.x | Docker integration | [0.8.0](#080---docker-in-the-file-manager) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.5.2 - Server management

**CHECKING**

- [x] Windows - 0.5.2 debug build, 31 plugins ready. The workspace suite with all features passed 1,040 tests and skipped 62. Separate checks passed against OpenSSH and SFTP, and both languages rendered correctly with D3D11.
- [x] Linux - 0.5.2 debug build, 29 plugins ready. The workspace suite with all features passed 1,011 tests and skipped 40. Separate OpenSSH and SFTP checks passed. In Debian 12 with Xvfb, the menu opened on release and the reset affected only the two selected servers. Mesa 25.0.7 worked with default settings. Mesa 22.3.6 showed a black window with software Vulkan and worked with OpenGL.
- [x] macOS - 0.5.2 on Apple Silicon, 29 plugins ready. The workspace suite with all features passed 1,026 tests and skipped 39. Across 0.5.2 builds, 14 of those passed separately with an isolated SSH agent, a local OpenSSH and SFTP server, loopback sockets, a sample XML export and a terminal rendering benchmark. All 31 packaging tests passed. Both full and core preview DMGs passed mounting, signature, CLI launch and checksum checks.

### In-place updates on Windows

**CHECKING**

When updating an all-users installation from a working directory containing spaces, Windows Installer returned `1639` (“Invalid command line argument”) before prompting for elevation. The updater passed an empty `MSIINSTALLPERUSER=` argument that consumed part of the working directory. Use `ALLUSERS=1` on its own and let Windows request elevation when needed.

Replace the application files in the existing folder without uninstalling Itinavis first. Preserve the `Software\Itinavis` registry key and show the new version in a single entry in **Installed apps**. Leave shortcuts and pins untouched.

- [x] Windows Sandbox - reproduced error `1639` with the 0.5.1 updater arguments and the 0.5.2 MSI from `C:\Program Files\Itinavis`. The installer log showed the path truncated at the first space.
- [x] Windows Sandbox - the corrected command updated 0.5.1 to 0.5.2 from the same directory. The installed executable matched the new build. The SSH plugin remained selected. Both desktop and Start menu shortcuts kept their contents, timestamps and icons. MSI changed the ProductCode after copying the files and left one entry in **Installed apps**.
- [x] Windows Sandbox - explicitly uninstalling 0.5.2 removed both shortcuts and the application registration. A clean installation created both selected shortcuts using the icon embedded in the executable.
- [x] Windows Sandbox - the `0.5.1-test` build with the updater from `a5ee884` found a locally signed 0.5.2 update both at startup and through **Help > Check for updates**. **Install and restart** downloaded the package and launched Windows Installer with `ALLUSERS=1` from `C:\Program Files\Itinavis`.
- [x] Windows Sandbox - Windows Installer returned `0` and Itinavis restarted automatically into 0.5.2. The desktop, Start menu and pinned taskbar shortcuts kept their hashes and timestamps. After closing Itinavis, the same taskbar pin launched the verified 0.5.2 executable.
- [ ] Windows - install 0.5.2 **For all users** and launch it from the Start menu without elevation. When a newer signed build is available, select **Install and restart**. Decline the administrator prompt and check that the old version still runs. Retry, approve the prompt and check that the new version opens. The Sandbox session already had administrator privileges, so no prompt appeared.

### Default username and SSH key for new servers

**DONE**

Let users set a default username and SSH key in the application settings. When they choose **Add server** in **Server list**, prefill the new SSH profile with those values. An override in one profile should apply only to that server. Changing the defaults must leave saved profiles untouched.

- [x] Windows - 0.5.2, UI tests saved both defaults, prefilled a new SSH profile and kept edits local to that profile.
- [x] Linux - 0.5.2, UI tests saved both defaults, prefilled a new SSH profile and kept edits local to that profile.
- [x] macOS - 0.5.2, UI tests saved the username and key, prefilled a new SSH profile and verified that editing it left saved servers unchanged.

### Adding a key to the SSH agent after sign-in

**DONE**

On Linux, Windows and macOS, offer to add a key to the local SSH agent after a successful sign-in with that key if the agent is already running. This lets users reuse it for later connections. Declining should leave the current session and the agent's keys unchanged.

**Verification.** On Linux, Windows and macOS, sign in with a key while the agent is running with no keys loaded. Decline the offer and check that the agent stays empty. Accept on the next sign-in and check that the key appears. With the agent stopped, no offer should appear.

- [x] Windows - 0.5.2, in-memory SSH and agent tests covered an unavailable agent, refusal, consent, failure and reuse of the matching key.
- [x] Linux - 0.5.2, in-memory SSH and agent tests covered an unavailable agent, refusal, consent, failure and reuse of the matching key.
- [x] Windows Sandbox - 0.5.2, tested against an empty Windows OpenSSH service. Declining kept it empty, accepting added one matching key and signing in again reused it after the key file was encrypted.
- [x] Linux - 0.5.2, repeated the same sign-ins with an isolated OpenSSH `ssh-agent`. Only the accepted key appeared and the next sign-in used it.
- [x] macOS - 0.5.2, declining left a disposable OpenSSH agent empty. Accepting added only the test key. The next sign-in reused it after the key file was encrypted.

### Terminal profiles when importing sessions from XML

**DONE**

The importer currently copies appearance settings into each connection without saving the named terminal profile for reuse. Preserve how each session gets its appearance and respect the fields selected in **Import settings**.

- If a session uses a named terminal profile, copy it once to **Terminal profiles** under its original name. Assign that copy to every imported server that used the profile and make it available to other servers.
- Keep manual settings under **Individual overrides** for that server. Do not create or assign a profile just because the values match.

**Verification.** Import two sessions that share a named terminal profile and a third with the same appearance set manually. Check that the first two share one copy under the original name and the third has only manual overrides.

- [x] Windows - 0.5.2, the XML tests linked two sessions to one named profile, kept matching manual values independent and checked field exclusions and name conflicts.
- [x] Linux - 0.5.2, the XML tests linked two sessions to one named profile, kept matching manual values independent and checked field exclusions and name conflicts.
- [x] macOS - 0.5.2, the XML import test reloaded two sessions linked to one named profile. Changing its font size from 21 to 18 left the manual setting at 21.

### Visible branches in the server tree

**DONE**

In **Server list**, indentation alone makes it hard to tell which folder contains a server. Follow the [tree mockup](docs/images/roadmap/sidebar-trees.webp) for both servers and saved commands.

- Use consistent indentation, folder icons and disclosure arrows. Draw fine vertical lines with short branches to the children of each folder. End each line at its last visible child. Give servers and commands distinct icons.
- Update the lines when filtering or collapsing a branch. Keep checkboxes aligned and preserve group selection, keyboard navigation, context menus and the optional username and address line.
- Use compact rows by default, with the same height for folders and servers. **Show login and address** switches the whole tree between compact and two-line rows. Keep the checkbox display toggle next to the sort menu and the selection checkbox above the column it controls.
- Keep the same three buttons regardless of the double-click setting. Use a terminal for SSH on the left, a rectangle with a horizontal divider for both tabs in the middle and a folder for SFTP on the right. Show only actions supported by the profile.
- In **Saved commands**, group **New** and **Open TOML** on the left with an icon for each action. Keep **Refresh** on the right. Scroll all commands in one list below the search field and buttons. Keep the scroll position when returning from the editor.

**Verification.** Expand two nested folders, each with a server of the same name. Search for that name, then collapse one folder. In both themes the remaining server should be easy to trace to its parent, with no stray lines.

- [x] Windows - 0.5.2, 22 sidebar and selection tests passed, including branch endpoints, filtering identical names and collapsing a nested folder in both themes, and reopening a command folder.
- [x] Linux - 0.5.2, 22 sidebar and selection tests passed, including branch endpoints, filtering identical names and collapsing a nested folder in both themes, and reopening a command folder.
- [x] Windows - 0.5.2, 51 tests passed. Checked both row heights, checkbox alignment, selection at minimum width and all three launch modes after changing the double-click setting. SFTP opened above SSH. **New**, **Open TOML** and **Refresh** worked. **Back to commands** restored the exact position of the last row with 40 and 55 commands. `packaging/Test-Install.ps1` installed the guide images in both languages.
- [x] Linux - 0.5.2, Debian 12 with DejaVu Sans. All 50 tests passed in each language. At 14 rem, **Select all** and **Deselect** fit between the master checkbox and trash button. Checked both row heights, the checkbox column and all three connection modes. SFTP opened above SSH. **New**, **Open TOML** and **Refresh** worked. **Back to commands** restored the last row with 40 and 55 commands.
- [x] macOS - 0.5.2, 29 tests passed, including both row heights, aligned checkboxes and all three connection modes. SFTP opened above SSH. With 55 commands, **Back to commands** restored the last row. In the native window, scrolling and dragging the scrollbar left search and actions in place. Both languages and themes checked.
- [x] macOS - 0.5.2 build `b3d20ea`. At 14 rem in English and Russian, both buttons fit between the master checkbox and trash button on one row. They selected all four servers and cleared the selection. Widening the sidebar restored **Clear selection** and **Снять всё** in place of **Deselect** and **Снять**.

### Fast sidebar resizing

**DONE**

Use the release position when dragging the edge of the servers and commands sidebar. Even if the system delivers only one move, the sidebar should resize by the full drag distance. Preserve width limits, arrow keys and double-click reset.

- [x] Windows - 0.5.2, a single GPUI move widened pinned and floating sidebars on either side by 96 px from minimum width. Narrowing followed the release position and stopped at the minimum when dragged past it.
- [x] Linux - 0.5.2, under Xvfb the GPUI test widened both pinned and floating sidebars on either side by 96 px. A 45 px move followed by release at 80 px narrowed them by 80 px. Further dragging stopped at the minimum.
- [x] macOS - 0.5.2, a single 96 px move changed the width from 224 to 320 px on either side. Quick drags in the native window resized the sidebar from 14 to 20 rem, back to 14 and then to 19 rem.

### Icons on the bottom and vertical toolbars

**DONE**

Use the same icon for each action on the bottom toolbar, between panes and in the pane menu. Place the icon on the left of the command name and the shortcut on the right. Hide all names when one stops fitting. If any shortcut no longer fits, keep only the icons across the row. Always show the name and assigned shortcut on hover, including the reason when an action is unavailable.

- [x] Windows - 0.5.2, GPUI tests in English and Russian covered widths from 336 to 1600 px at 100%, 125%, 150% and 200% scale. D3D11 snapshots at 150% showed all F2-F8 buttons switching layouts together without clipping text. Tooltips included the action and key, plus the reason for disabled commands.
- [x] Linux - 0.5.2, in English and Russian Xvfb windows, narrowing from 1400 to 560 and 336 px hid titles first, then keys. Both returned when widened. The F2 tooltip requested a single item and enabled F3 showed its title and key.
- [x] macOS - 0.5.2, from 336 to 1400 px the whole row switched together in both languages, with icons on the left and shortcuts on the right. Checked tooltips for enabled and disabled actions, reordered buttons, a command without a shortcut and matching icons between panes.

### Five main menus

**DONE**

Keep **File**, **Edit**, **View**, **Window** and **Help** on the menu bar. Move **Network** and **Tools** under **File**, and **Selection** and **Search** under **Edit**. Put **Settings** under **View** on Windows and Linux. On macOS group settings, version information and update checks in **Itinavis**. Keep shortcuts and the visibility and order of commands in each group.

- [x] Windows - 0.5.2, GPUI tests opened a new tab from File with the mouse, Tools with Alt and the arrow keys, and Selection with F10 and the arrow keys. Enter marked both files. Focus returned to the workspace after each command.
- [x] Linux - 0.5.2, Edit > Selection marked all 17 items in English and Russian Xvfb windows. After loading a custom layout in GPUI, the Insert command was hidden, Ctrl+A preceded Shift+Space and Enter marked both test files.
- [x] macOS - 0.5.2, the native menu switched from Russian to English without restarting. Opened settings and About with the update button from the application menu, and Search and Server list from submenus. F3 still opened a file after hiding the viewer command. A two-window test verified dispatch to the active window.

### Server list context menu

**DONE**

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
- **Reset appearance** - restore the default terminal appearance for one or more selected servers in a single action.
- **Search and tree view** - find, find next, expand or collapse all folders, refresh, sort the tree and toggle profile descriptions.

- [x] Windows - 0.5.2, dragging with the right button opened the menu on release. Tests checked SSH and SFTP tab order, a single new window or pane, search, refresh, copying, moving, export and the arguments read back from a `.lnk` file.
- [x] Linux - 0.5.2, the same menu and selection tests passed. A `.desktop` file kept the workspace path and profile ID. Starting with `--server 42` opened the matching SSH tab.
- [x] macOS - 0.5.2, dragging with the secondary button opened the menu on release. The menu showed two servers and no desktop shortcut. UI tests checked SSH and SFTP tab order, one window or pane, copying, moving and the contents of the exported file.

### Resetting terminal appearance for several servers

**DONE**

A server can keep using a large font after the user reduces the default font size. It may be unclear why this happens. The font size set manually or in the assigned terminal profile takes precedence. Today the user has to open each server’s settings separately and choose **Inherit appearance**.

In **Server list**, let users select the affected servers, right-click any of them and choose **Reset appearance**. Clear the terminal profile assignment and manual appearance overrides for the entire selection. Keep the saved terminal profiles, unselected servers and all other connection settings unchanged.

**Verification.** Set a large font manually on five servers and through a shared terminal profile on two more. Reset all five and one of the two that share the profile. Open new sessions and check that the six selected servers use the default font and follow subsequent changes to its size. The seventh should still use the large font from the shared profile.

- [x] Windows - 0.5.2, after saving and reloading seven servers, all six reset profiles followed the global font size from 14 to 18. The seventh stayed at 31. The shared design and connection settings were unchanged.
- [x] Linux - 0.5.2, after saving and reloading seven servers, all six reset profiles followed the global font size from 14 to 18. The seventh stayed at 31. The shared design and connection settings were unchanged.
- [x] macOS - 0.5.2, after saving and reloading seven servers, six followed the default font size from 14 to 18. The seventh stayed at 31. The shared profile and connection settings were unchanged.

## 0.5.3 - Terminal controls

### Special symbols and emoji in the terminal

On macOS, the Itinavis shell prompt shows a boxed question mark instead of the Git branch icon before `master`. Some emoji are also missing. Check Powerline symbols, shell font icons, arrows and emoji. Use a suitable installed fallback when the selected font lacks a glyph. Keep adjacent characters aligned to the grid, the cursor in place and the original text intact when copied.

**Verification.** Open the same Git directory in Itinavis and macOS Terminal with the same shell settings, prompt theme and font. Compare the icon before `master` and the prompt separators. In local and SSH terminals, check `AB`, `A🙂B` and `A👩‍💻B` at different font sizes. Compare the copied text with the original.

### Fewer buttons in local and SSH terminals

- Remove **New tab** and **Expand terminal** from the toolbar inside each terminal. Keep **+** on the tab strip and **File > New tab**. Leave the file navigation controls in place.
- To give a terminal its own window, drag its tab outside the window or choose **Move to new window** from the tab menu. Move the running session with its scrollback intact, without restarting the shell or reconnecting over SSH.

**Verification.** With the tab strip hidden in an SSH terminal, open the new tab menu from the keyboard. Dismiss the menu, restore the panes and drag the tab outside the window. The same SSH session and its output should appear in the new window.

### One active pane indicator for files and terminals

The line on the current tab marks the active pane. Local and SSH terminals also highlight their left edge when they have keyboard focus. File panes have no such stripe. Try removing the terminal stripe and using the same tab indicator for both. Keep it on the top edge for tabs above the pane and on the bottom edge for tabs below it.

**Verification.** Open a file pane beside two terminals. Move focus between the panes and the command bar. Check that the line marks only the active pane’s current tab and that it is clear which field or terminal will receive keystrokes. Hide the tab strip and check keyboard focus again before removing the stripe permanently.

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

### Saved commands sidebar design

**Saved commands** currently shows four entries per page. Folder names are part of each label, and the editor opens in place of the list. Start with the [folder tree and separate preview](docs/images/roadmap/sidebar-trees.webp). Keep one row per command so a long script leaves room to browse other names.

Before implementation, try the layout with **Server list** pinned above it, a multiline command and a parameter prompt. Keep editing inside **Saved commands** without changing the workspace width. Keep the selected command and its folder visible while reading the command.

### Finding and using saved commands

- Implement the chosen layout. Show the folder structure of existing names such as `Git/Status`. Keep commands without a folder easy to find. Search names and command text across folders and show the folder for each match.
- Keep creating and editing templates separate from using them. Show the full command below the tree with line breaks, indentation and scrolling. Keep the parameter field near **Insert into draft** when needed. Preserve the text and line breaks in the draft and leave it unsent.
- Keep temporary entries from **Open TOML** distinct from saved commands. Continue to save them individually.

**Verification.** In a narrow sidebar, find two commands named `Status` in different folders. Choose the multiline one, insert it into a draft and compare every line with the preview. Clear the search and check that the same command is still selected in its folder.

### Prompts for saved command parameters

Let users add a prompt to a saved command explaining what to enter before inserting it into the draft. For example, a command that changes directories could ask for a folder path. Keep existing templates without prompts working.

## 0.5.4 - Settings and tools

### Finding a settings page

In the dark theme, headings such as **Application** are easy to miss. In the light theme, adjacent groups of controls blend together. Use the [light](docs/images/roadmap/terminal-font-light.webp) and [dark](docs/images/roadmap/terminal-font-dark.webp) mockups to try the layout with all settings present. Compare how easily users can find a page and tell which controls belong together before implementing the layout.

- Review every page in **Application**, **Extensions**, **File panes** and **Tools**. Group pages by the task they support. Move **Terminal** from **Tools** to **Application**. Keep search results and direct links to settings working after the move.
- Give group headings more contrast and space above them. Indent pages, use recognizable icons beside their names and distinguish the selected page from keyboard focus. Keep group headings visible in search results.
- On the page itself, align labels and controls. Separate groups with spacing and distinct backgrounds. For example, **Terminal font**, **Style** and **Spacing** should be easy to tell apart in either theme.

**Verification.** In a narrow window in both themes, find **Application > Terminal** by browsing, then search for `Font` in English or `Шрифт` in Russian. Clear the search. Check that the selected page and its parent group remain easy to identify in both languages.

### Compact controls in settings

Use the same icon and selection conventions in settings and the editor toolbar. Start with **Terminal profiles > Font > Style**. Try a row of independent buttons for **Italic**, **Underline** and **Strikethrough**. Give each a styled letter, a short label and a checkmark when enabled. Show the combined effect in the preview. Keep font weight separate.

Keep **Smooth text** as a separate checkbox below the style buttons. Preserve size, weight, spacing and all other controls even when a mockup omits them. Apply the same conventions to other groups where icons help users recognize the choices. Give each button an accessible name and a visible keyboard focus indicator.

### Search and samples in the terminal font picker

On Windows, the list currently shows only font names. In **Terminal profiles > Font**, let users search installed monospaced fonts by part of the name. Show a sample beside each name in that font, using the same text throughout, for example `0O 1Il Aa {} ->`. Mark the current font and update the terminal preview on selection.

Keep **System monospace** available and retain **System fonts…** on macOS. Clearing a search or dismissing the list without choosing a font should leave the selection intact.

**Verification.** On Windows with several monospaced fonts installed, compare two samples, search for a name with no matches and clear the search. Choose a different font, check the preview and cancel the settings changes. Reopen the profile and check that the original font is selected.

### Text editor toolbar

Long rows of text buttons take space away from the document when they wrap. Before implementation, compare how rich text editors group actions, show active modes and handle limited space. Mock up **Preview** and **Edit** at wide and narrow widths. Keep the mode switch in the same place in both views.

- Make the top toolbar more compact. Use familiar icons for common actions such as saving, undoing and searching. Keep short labels where an icon alone could be ambiguous. Show the command name and keyboard shortcut in each tooltip.
- Group file actions, editing, search and version comparison. Use consistent icon sizes and spacing. Make toggles such as **Wrap lines** show their state even without color. In narrow panes, keep frequent actions visible and move secondary commands into a **More** menu. Restore them without duplicates when the pane widens.

### Disk usage analyzer

- Choose one name for the analyzer in each language and use it in menus, tabs, the plugin list, plugin settings and the user guide. For example, the Russian interface currently uses “Анализ места” in the menu and “Использование диска” in the plugin list.
- Add **Rescan selected folders** to the context menu in the analysis results. Let users select one or more folders at any depth and rescan only those folders and their contents. Refresh the size map, file and folder counts, and totals for all parent folders up to the scan root. Keep the results for other branches and the user's place in the tree.

**Verification.** Change files in two branches, rescan those folders, then compare the counts and sizes with a full scan. On APFS, include a directory reachable through two paths and check that it still counts once.

## 0.5.5 - Documentation and screenshots

### GitHub repository in About Itinavis

Add a GitHub icon and a [Repository on GitHub](https://github.com/Vitalick/itinavis) link to **About Itinavis**, separate from the update controls. Open the project home page in the browser. Add a short invitation beside the link, for example “If you like Itinavis, give it a star on GitHub.”

### README - a first look at Itinavis

Open the README with a brief explanation of what Itinavis does. Show how it combines a Commander-style dual-pane file manager (orthodox file manager, OFM) with control of multiple remote terminals in one window. Briefly explain how plugins add viewers and support for new storage systems. Credit the [GPUI Kit](https://gpui-kit.com/) team and explain that the interface is fully native and runs without an embedded browser engine.

Show what readers can do with two short examples. Give each a task heading, one readable screenshot, a short caption describing the result and a direct link to the relevant instructions. Keep setup details in the guide.

- **Copy a file to a server.** In the light theme, show a local folder and an SFTP folder side by side. Make it clear which file is selected, where it is going and where to see transfer progress.
- **Run a command on several servers.** In the dark theme, show several SSH terminals, the selected recipients and the shared command bar. Use `hostname` to show how each server's response appears in its own pane.

### GitHub repository description and topics

When revising the README, prepare a short English **Description** and a list of **Topics** for the repository's **About** section. Share them separately in chat for the maintainer to paste into GitHub.

- Lead with the dual-pane file manager and SSH client for Windows, macOS and Linux. Highlight working with local files, SFTP and S3 in one window and running a command on several servers at once.
- Choose topics people would use to find the app, such as `file-manager`, `ssh-client` and `sftp-client`. Check the description and topics against the latest release so they cover only available features.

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

## 0.8.0 - Docker in the file manager

### Check and extend the plugin SDK

Before implementing the Docker plugin, check whether the [plugin SDK](PLUGINS.md) lets a native plugin open a virtual folder from the selected pane, list and preview files, reuse the SSH connection behind an SSH or SFTP tab and open an interactive terminal. Keep passwords and private keys out of the plugin.

Reuse the filesystem and SSH APIs. Add only the missing operations to the SDK in this release. If an incompatible change is necessary, document which plugins it affects and how to migrate them.

### Register sidebar sections through the plugin SDK

The app currently creates the **Server list** and **Saved commands** buttons itself. The SDK's `menu` field identifies supported actions but cannot add a section to the left sidebar.

- Let a native plugin register a button and its panel alongside the two built-in lists. The plugin supplies a stable ID, localized title, icon, list or tree and actions for its items. The app renders the section and handles keyboard navigation, pinning and visibility.
- Let users open, pin and hide each section independently. Respect the existing sidebar visibility setting and keep the order and shortcuts of the two built-in lists.

**Verification.** Pin **Server list** and a plugin section. Disable the plugin and restart Itinavis. Its button and panel should disappear while **Server list** stays pinned. Re-enable the plugin and restart. Its button should appear exactly once.

### Open Docker locally or on a server

Add a native plugin that exposes a virtual **Docker** folder. Users can inspect the selected host without typing commands. A possible library name is `multi-docker` if the plugin provides both filesystem and terminal features.

- On Windows, Linux and macOS, open Docker from a local file pane even when the SSH plugin is disabled.
- From an SSH terminal or SFTP tab, use the existing SSH connection to check the current user's access to Docker on that server. Show the host in the file pane so users can distinguish local and remote resources with the same name.
- If the server only allows SFTP, Docker is unavailable or the user lacks permission, explain why the folder cannot open. Keep the current session usable.

One option is to add a **Docker** button next to **Server list** and **Saved commands** in the sidebar. Show the computer name for a local tab or the server name for an SSH or SFTP tab. Below it, show a tree with **Containers**, **Images** and **Volumes**. Selecting an item in the tree opens its folder in a file pane.

### Browse containers, images and volumes

Inside **Docker**, let users open an item as a folder, navigate up and down the directory tree and preview files with the usual file pane controls.

| Folder | What users can open |
| --- | --- |
| Containers | Show each container's name and state. Browse files in running and stopped containers without changing their state. |
| Images | Select an image by tag or ID and browse its filesystem read-only, even if no container uses it. Do not run the image's startup command. |
| Volumes | Open a volume directly by name, even if no container mounts it. |

**Verification.** Prepare two volumes with the same name and different test files, one locally and one on the server. Detach both volumes. Open the local volume, then open the remote one from SSH and SFTP tabs. Each pane should show only the file for its host. Browse an unused image and a stopped container. The image's startup command should never run and the container should remain stopped.

### Terminal inside a running container

Explore opening a terminal in the selected running Docker container directly from the file pane, both locally and over SSH. If the container has no shell, keep file browsing available.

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

- Explore opening a terminal inside a running container managed by a runtime other than Docker.
- Connect through multiple SSH jump hosts and manage active tunnels. Open an SFTP command tab even when the server does not provide a shell.
- Let scripts control windows and tabs and react to session events.
- Open remote desktops in RDP tabs on Windows.

### Document and table previews

Extend PDF viewing to macOS and Linux and add table previews for Parquet, ORC and Avro.

### Syncing settings through Git

Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.
