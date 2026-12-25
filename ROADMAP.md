English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.5.x | Terminals, settings, tools and documentation | [0.5.3](#053---terminal-controls) **CHECKING** · [0.5.4](#054---settings-and-tools) · [0.5.5](#055---documentation-and-screenshots) |
| 0.6.x | Update channels and project refactoring | [0.6.0](#060---update-channels) · [0.6.1](#061---project-refactoring) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |
| 0.8.x | Docker integration | [0.8.0](#080---docker-in-the-file-manager) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.5.3 - Terminal controls

**CHECKING**

### UAC prompt for all-users updates on Windows

**CHECKING**

On an installation set up **For all users**, the update from 0.5.1 to 0.5.2 failed again with Windows Installer error `1639` (“Invalid command line argument”). Selecting **Install and restart** did not bring up a UAC prompt. The installed version, 0.5.1, supplies the MSI arguments. The fix for paths containing spaces applies to updates started from 0.5.2 or later.

Fix how Itinavis launches the installer so Windows displays a UAC prompt when elevation is needed. Users should be able to update without first running Itinavis as administrator or uninstalling it.

- [x] Windows Sandbox - the `0.5.1-test` build with the corrected updater from `a5ee884` updated to 0.5.2 from `C:\Program Files\Itinavis` without error `1639`. The SSH plugin, shortcuts and taskbar pin were preserved. Itinavis was already running as administrator, so the UAC prompt could not be tested.
- [x] Windows Sandbox - reproduced `1639` on 0.5.1. Running the test 0.5.3 MSI directly in quiet mode preserved `C:\Program Files\Itinavis`, machine scope, both shortcuts and the SSH plugin.
- [x] Windows Sandbox - installed the 0.5.2 and 0.5.3 test MSIs in sequence as SYSTEM with `ALLUSERS=1`. Exit code 0, same machine installation folder, shortcut hashes and SSH plugin.
- [ ] Windows - install 0.5.2 **For all users** in `C:\Program Files\Itinavis`, launch it from the Start menu without elevation and select **Install and restart** for a signed 0.5.3 build. Expect a UAC prompt instead of error `1639`. Decline it and check that 0.5.2 still opens. Retry, approve the prompt and check that 0.5.3 starts automatically.
- [x] Windows - 19 updater tests passed on 0.5.3, including spaces and Cyrillic in paths, installation scope and package signatures.
- [ ] Windows - from an unelevated all-users installation of 0.5.3, decline and then accept UAC for a newer signed release. Expect 0.5.3 to reopen after cancellation and the new version to start with normal privileges after approval.

### Special symbols and emoji in the terminal

**CHECKING**

On macOS, the Itinavis shell prompt shows a boxed question mark instead of the Git branch icon before `master`. Some emoji are also missing. Check Powerline symbols, shell font icons, arrows and emoji. Use a suitable installed fallback when the selected font lacks a glyph. Keep adjacent characters aligned to the grid, the cursor in place and the original text intact when copied.

**Verification.** Open the same Git directory in Itinavis and macOS Terminal with the same shell settings, prompt theme and font. Compare the icon before `master` and the prompt separators. In local and SSH terminals, check `AB`, `A🙂B` and `A👩‍💻B` at different font sizes. Compare the copied text with the original.

- [x] Windows - 0.5.3 copied the three strings intact with B in the expected columns through ConPTY (Windows PowerShell, UTF-8) and loopback OpenSSH. Verified the arrow, branch icon and separators in DirectWrite at 12, 20 and 32 px with smoothing on and off.
- [x] Linux - 0.5.3 in Docker copied all three strings intact with B in the expected columns through a local PTY and OpenSSH.
- [x] macOS - 0.5.3, local PTY and loopback SSH tests copied all three strings intact and kept B in the expected column. Checked the branch icon, separators and emoji in Itinavis at 11, 16 and 20 px.
- [ ] macOS - compare the same Git prompt in Terminal and Itinavis with matching fonts and shell settings. Automated access to the Terminal window was blocked.

### Fewer buttons in all tabs, panes and dialogs

**DONE**

In every layout, remove **New tab** and the expand/restore toggle wherever they appear on toolbars inside tabs, panes and dialogs.

- In local and SSH terminals, remove **New tab** and **Expand terminal** / **Show both**. Leave the file navigation controls in place.
- In **Size map**, **Find files** and **Batch rename**, remove **Fill window** / **Restore size**. Check the other tools for these buttons as well.
- Keep **+** on the tab strip and **File > New tab**. Preserve keyboard shortcuts and the ability to expand a pane and restore its previous size.
- To give a terminal its own window, drag its tab outside the window or choose **Move to new window** from the tab menu. Move the running session with its scrollback intact, without restarting the shell or reconnecting over SSH.

**Verification.** In a split layout, expand **Size map** and restore the previous layout without interrupting the folder scan. With the tab strip hidden in an SSH terminal, open the new tab menu from the keyboard. Dismiss the menu, restore the panes and drag the tab outside the window. The same SSH session and its output should appear in the new window.

- [x] Windows and Linux - 0.5.3 UI tests covered the size map during layout changes, the menu with hidden tabs and moving a simulated SSH session with its scrollback.
- [x] Windows - in 0.5.3 both native drag tests moved tabs across temporary windows and exercised detachment.
- [x] macOS - 0.5.3, UI tests covered resizing the size map, the hidden tab menu and moving a simulated SSH session with its scrollback and subsequent output.

### One active pane indicator for files and terminals

**DONE**

The line on the current tab marks the active pane. Local and SSH terminals also highlight their left edge when they have keyboard focus. File panes have no such stripe. Try removing the terminal stripe and using the same tab indicator for both. Keep it on the top edge for tabs above the pane and on the bottom edge for tabs below it.

**Verification.** Open a file pane beside two terminals. Move focus between the panes and the command bar. Check that the line marks only the active pane’s current tab and that it is clear which field or terminal will receive keystrokes. Hide the tab strip and check keyboard focus again before removing the stripe permanently.

- [x] Windows and Linux - 0.5.3 tests switched between files, two terminals and the command field with top, bottom and hidden tab bars.
- [x] macOS - 0.5.3, UI tests switched focus between files, two terminals and the command field with top, bottom and hidden tab bars. Only the active tab had the line.

### Shell names in local terminal tab titles

**DONE**

Use the name of the shell launched for each local terminal as its default tab title. Keep custom tab titles and the numbering of tabs that run the same shell.

- On macOS and Linux, launching the shell specified by `$SHELL` can leave the tab labeled `SHELL`. Use the executable name from the path, for example `zsh` for `/bin/zsh` or `bash` for `/bin/bash`.
- On Windows, keep distinct titles such as **Windows PowerShell**, **PowerShell 7** and **CMD**.

**Verification.** On macOS or Linux, launch Itinavis with `SHELL=/bin/zsh` or `SHELL=/bin/bash` pointing to an installed shell. With no saved shell preference, open a local terminal and restore the tab after restarting Itinavis. The tab should show `zsh` or `bash` both times.

- [x] Windows - 0.5.3 tests covered shell names, duplicate numbering and custom tab names.
- [x] Linux - on 0.5.3 under X11 with `SHELL=/bin/bash` and no saved choice the tab showed `bash` both at launch and after restarting the application.
- [x] macOS - 0.5.3, with `SHELL=/bin/zsh` and no saved choice, the tab showed `zsh` on launch and after restart.

### Show the Windows shell name before launch

**DONE**

The **+** and **File > New tab** menus only say **Local terminal**. Show which shell will launch, using the same name as the default tab title. If the saved shell is unavailable, show the name of the shell that will open instead. Keep the shell picker available through **Ctrl+Alt+P**.

**Verification.** On Windows, use **Ctrl+Alt+P** to select **CMD**, enable **Remember the shell and emulation** and start the terminal. Check that both menus show **CMD** and that choosing it opens a **CMD** tab. Repeat with PowerShell.

- [x] Windows - on 0.5.3 both menus showed the saved CMD or Windows PowerShell and fell back to the available PowerShell for an unavailable shell.
- [x] Windows - used `Ctrl+Alt+P` on 0.5.3 to choose and remember CMD and Windows PowerShell. Both menus and the new live ConPTY tabs matched the selected shell.

### Command bar and recipient picker

**DONE**

- Keep three labeled controls visible in the bottom bar even with one terminal open. Right-clicking the bar should also open a menu with the same settings.
- **Recipients** - add a dropdown arrow and label the button with the server name for one recipient (`Recipients · build-01 ▾`) or the number of terminals for several (`Recipients · 3 terminals ▾`). List all selected names at the top of the picker.
- **Direct input** - show the current mode in the button label. Add the tooltip “While the cursor is in this field, each keystroke goes straight to the selected terminals. You don’t need to press `Enter` to send. Press `Esc` to return to the draft.”
- **Delivery** - replace the symbols on the button with **All at once** or **One at a time · 150 ms**. Apply the delay only between deliveries of a complete command to different terminals. Explain that direct input has no delay.

Arrange recipient groups by pane position in the workspace. Replace internal labels such as “Group 19” with the pane location and show the pane color if set. For a partial selection, show the count, for example `2 of 3`.

- [x] Windows - on 0.5.3 verified the three controls, repeated clicks on Recipients, the context menu and layouts at 336 and 560 px.
- [x] Linux - checked 0.5.3 under X11 with one recipient, three panes in layout order, selected names and both delivery modes.
- [x] macOS - 0.5.3, UI tests checked all three buttons, the menu, compact layouts, pane order and partial recipient selection.

### Changing recipients during direct input

**DONE**

Let users change recipients without leaving direct input mode. Keep the selection when the mode is turned off.

Remove the preview of recent keystrokes from the command bar. Keep the field empty, with the focus highlight, caret and recipient indicator visible. Do not retain typed characters or copy them into the draft on exit.

- Show a clickable recipient indicator on each terminal tab. Distinguish tabs selected for the next broadcast from those currently receiving input.
- Clicking the indicator should add or remove that terminal without switching tabs, changing the regular tab selection or starting a broadcast. Keep the indicators and the recipient list in the command bar in sync.
- Select tabs with Ctrl (⌘ on Mac) or Shift and start direct input for the selected terminals from the tab strip or context menu. Selecting tabs alone keeps recipients unchanged. Starting from the tabs leaves any draft unsent. Let users choose the selected terminals for a prepared command in **Recipients**.
- Highlight tabs receiving shared input and show a keyboard on each. When paused or after Esc, keep recipient marks without the live highlight.

**Verification.** With three terminals open and sequential delivery selected, enable direct input for the first two. Use the tab indicators to replace the second recipient with the third. Type `hostname` without pressing `Enter`. Only the first and third terminals should receive the keystrokes, with no delay between them. Press `Esc` and check that the draft contains no typed characters.

- [x] Windows and Linux - the three-terminal test on 0.5.3 verified delivery without a delay, the empty draft after Esc and preserved recipients.
- [x] Linux - under X11 with sequential delivery, typing `hostname` without Enter reached only the first and third bash shells.
- [x] Windows - 0.5.3 tests checked Ctrl and Shift, recipients, highlights, pause, Esc, hidden tabs, skipping a folder and preserving a draft.
- [x] Linux - the same tests passed on 0.5.3. Under X11, Ctrl selection and the keyboard button highlighted the first and third bash tabs. Only these received `hostname`.
- [x] macOS - 0.5.3, three-terminal tests covered ⌘ and Shift, live highlights, recipient changes, delivery without delay, pause and draft preservation after Esc.

### Saved commands sidebar design

**DONE**

Place **Saved commands** below **Server list**. Keep one row per name in the [folder tree](docs/images/roadmap/sidebar-trees.webp). Leave room for the list when selecting a command. Show the text on demand with the eye button. Open the editor and parameter entry in separate dialogs. Keep the sidebar width and the selected row visible.

- [x] Windows and Linux - 0.5.3 UI tests covered a long command, parameter and editor in the narrow sidebar below pinned servers. Checked both localized screenshots on Windows.
- [x] macOS - 0.5.3, with both panels pinned, servers appeared above commands. Checked selection, optional preview and the separate editor in a narrow sidebar.
- [x] Windows and Linux - 0.5.3, with both panels pinned at 224 px, the long command stayed visible and selected when the preview opened and closed.

### Finding and using saved commands

**DONE**

- Implement the chosen layout. Show the folder structure of existing names such as `Git/Status`. Keep commands without a folder easy to find. Search names and command text across folders and show the folder for each match.
- Use **Show command text** to reveal a scrollable preview with line breaks and indentation below the tree. When choosing **Insert into draft**, prompt in a dialog if the command has a variable. Preserve formatting and leave the draft unsent.
- Keep temporary entries from **Open TOML** distinct from saved commands. Continue to save them individually.

**Verification.** In a narrow sidebar, find two commands named `Status` in different folders. Choose the multiline one, insert it into a draft and compare every line with the preview. Clear the search and check that the same command is still selected in its folder.

- [x] Windows and Linux - 0.5.3 tests found both `Status` commands, checked draft lines and indentation, restored selection and saved individual temporary TOML commands.
- [x] Linux - in 0.5.3 under X11, selected `Git/Status` from two matches, cleared the search and inserted two lines with `./project` in the draft without executing them.
- [x] macOS - 0.5.3, UI tests found two `Status` commands, kept the selection after clearing search, inserted a multiline draft without running it and saved a TOML entry.
- [x] Windows and Linux - 0.5.3, after parameter entry, **Insert into draft** preserved blank lines, spaces, tabs and the trailing newline.

### Prompts for saved command parameters

**DONE**

Add **Insert `{{value}}`** to the editor and explain where the label appears. When running or inserting a command, show `Folder path {{value}}` above the field and only `{{value}}` inside it. Use `Value {{value}}` for commands without a custom label. Replace all occurrences with the same value.

- [x] Windows and Linux - 0.5.3 tests covered saving and changing prompts, literal substitution and reading existing templates.
- [x] macOS - 0.5.3, verified the custom label above the field and the `{{value}}` placeholder. Tests covered editing the label, old templates, repeated markers and cancellation.
- [x] Windows and Linux - 0.5.3, inserted `{{value}}` twice using the editor button. Reopening kept the `Project` label. Each run started with an empty field and used one value in both places.

### Icons on low-density displays

**DONE**

Provide a small-size variant for each icon. At 100% scale the terminal, two panes and folder in the server list should be easy to distinguish. Preserve detail on high-density displays.

- [x] Windows and Linux - rendered all 1,830 small icons at 12×12 px in 0.5.3. On Windows checked the three buttons in light and dark themes at 100%, 125%, 150% and 200%.
- [x] Linux - in the 0.5.3 X11 server list at 100%, the three actions are distinct.
- [x] macOS - 0.5.3, checked the terminal, split view and folder icons in the server list at 1× and 2×.

### Grouped button borders

**DONE**

Highlight the entire outline on hover, press and selection, including the left side of the middle and right buttons. Keep button dimensions and thin dividers.

- [x] Windows and Linux - 0.5.3 tests checked the left divider and stable dimensions across scale changes. On Windows checked screenshots of all three hover positions in both themes.
- [x] Linux - under X11 at 100% on 0.5.3, the hover outline closed on all three buttons.
- [x] macOS - 0.5.3, tests covered hover, press and selection of the middle and right buttons with stable edges and dividers at 100%, 125%, 150% and 200%.

### Running commands from the saved list

**DONE**

A single click selects the command. A double-click runs the command with the command bar's recipients and delivery order. Provide a Run button below the list and move editing, deleting and inserting into the draft to the context menu. Close the editor after saving. Reopening the sidebar returns to the list even when the editor was open at closing time.

Create and edit a command in a separate dialog. Highlight it according to the selected language (plain text, SH, Bash, CMD or PowerShell) and remember the choice with the command.

For multiple recipients, show their names and let the user cancel. Allow disabling the prompt in the dialog and restoring it in settings.

- [x] Windows - 0.5.3, checked selection, execution, parameters, draft preservation, cancellation, confirmation settings, saving and closing the editor.
- [x] Linux - 0.5.3, list and dialog tests passed. Under X11, cancellation sent nothing and confirmation ran the command in two tabs without replacing the draft.
- [x] macOS - 0.5.3, verified selection, preview and cancellation in the app. UI tests covered double-click, editing, parameter entry, recipient confirmation and the unchanged draft.
- [x] Windows and Linux - 0.5.3, after double-clicking, cancelling either the value prompt or the confirmation sent no data. Confirming both sent the command once to each of the two selected terminals and nowhere else.

### Importing commands and identifying server issues in XML

**DONE**

Import saved commands along with connection profiles. Identify each problematic server by name and explain the issue. Leave imported commands unexecuted.

- [x] Windows - 0.5.3, checked XML without servers, mixed imports, duplicates, named server issues and unchanged profiles on a command read error. A local preview found 7 distinct commands and identified 4 skipped sessions.
- [x] Linux - 0.5.3, verified command parsing, multiline text, commands without servers, mixed imports and the name of a skipped server.
- [x] macOS - 0.5.3, a local XML preview found two distinct commands, preserved multiline text and identified the server with an invalid port. Import tests passed.

### Commands and quick view on the top bar

**DONE**

Choose commands in the saved list to show left of Search. Run a pinned command with one click, with the same parameter and confirmation handling. Place **Saved commands** below **Server list** on the sidebar. Use a small play triangle inside a frame to distinguish commands from folder arrows. Keep the plain triangle on **Run**. Separate pinned commands from Search with a short vertical line. Add an eye button immediately to the right of Search to toggle quick view. Keep disabled buttons borderless.

- [x] Windows - 0.5.3, checked pinning, loading without opening the list, overflow in a narrow window and unpinning.
- [x] Linux - 0.5.3, checked pinning, startup, overflow and quick view. Under X11, a pinned command prompted for two tabs. Settings restored the disabled confirmation.
- [x] Windows and Linux - 0.5.3, D3D11 screenshots in both themes and X11 showed commands below servers, framed play icons and a divider before Search. Disabled Search and Quick view stayed borderless on a terminal tab.
- [x] Linux - on Debian 12 under Xvfb, both 0.5.3 AppImages displayed the UI and closed normally with OpenGL and with software Vulkan on Mesa 25.0.7. The application window stayed black with software Vulkan on Mesa 22.3.6.
- [x] macOS - 0.5.3, tested pinning, overflow and quick view. Verified the button order, command icons, divider and borderless disabled buttons in the app.

### Tab context menu and recipient colors

**DONE**

Open the rename dialog by default on a tab double-click. Show a send icon on recipients of a prepared command. Group tab actions by purpose and add icons. Highlight terminals receiving live input in violet. Keep other running terminal labels neutral and distinguish elevated privileges and errors.

- [x] Windows - 0.5.3 tests passed for single and multiple tab menus, recipient markers, double-click rename and updated names in the command bar.
- [x] Linux - checked both menus and violet input highlights on 0.5.3 under X11. After renaming to `demo`, the command bar and confirmation showed `demo, bash`.
- [x] macOS - 0.5.3, UI tests covered tab menus, double-click rename, updated recipient names and live input highlights.

### Reconnecting with Enter

**DONE**

Keep the tab after an SSH session ends and show a reconnection hint. When the disconnected terminal has focus, Enter reconnects to the same server in that tab. Keep Enter available in fields and dialogs and avoid starting a second attempt.

- [x] Windows - 0.5.3, checked Enter after SSH disconnect, repeated presses, search focus, one-time connections and a closed local shell.
- [x] Linux - on 0.5.3 under X11, Ctrl+D on a test OpenSSH server showed the hint. Enter reconnected in the same tab and `echo again` returned `again`.
- [x] macOS - 0.5.3, Ctrl+D ended a loopback SSH session. Enter reconnected in the same tab and `echo again` returned `again`. Tests covered repeated Enter and input fields.

### Copying in the same folder

**DONE**

When two panes show the same local folder, allow **F5** and the **Copy** button in the bottom bar. In **Ask** mode, offer to keep both items, name the copy, skip or cancel when names match. Allow replacement only for different files. Prefer a different writable folder when available and keep moves onto the same item blocked.

- [x] macOS - 0.5.3, the bottom button created a numbered copy after **Keep both**. F5 allowed replacing the separate copy. Its contents matched the original. Tests covered four layouts, custom names, cancellation and copying a folder and a file.
- [x] Windows and Linux - 0.5.3 UI tests used F5 and the bottom button with both panes in one folder. Kept both files and created a named copy. Cancellation preserved the old copy, confirmation replaced only the copy, and the original stayed byte-for-byte identical.

### Periodic update checks and progress

**DONE**

Check for updates at startup, every four hours and on demand. Query both sources afresh without caching results. Allow two seconds to connect. Show signature verification stages and a separate line for each source. Until the second source goes live, label it **Alternative source** without the address. Skip package and package signature requests for current and older versions.

**Verification.** Windows covers the shared logic.

- [x] Windows - 0.5.3 tests covered startup and two four-hour intervals with a virtual clock. The timer left downloads and confirmation dialogs intact. A local server saw fresh catalog requests on each check, no package traffic for current or older versions and signature, availability and fallback download checks for newer versions.
- [x] Windows - the 0.5.3 portable test build at 760 pixels showed both languages, source labels without the domain, download and signature verification stages. At startup and on demand, GitHub responded while the alternative source could not connect. The dialog reported no updates in 2.1-2.2 seconds.
- [x] Windows - 0.5.3 passed 1,088 Rust tests including 24 updater tests, formatting, Clippy and 30 packaging tests. Installation, upgrade and rollback passed in staging. Checksums matched all four MSI and ZIP packages.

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
