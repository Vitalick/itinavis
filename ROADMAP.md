English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.5.x | Workspace, connections, settings, editor and disk usage | [0.5.1](#051---workspace-layout) **DONE** · [0.5.2](#052---server-management) · [0.5.3](#053---terminal-controls) · [0.5.4](#054---settings-and-tools) · [0.5.5](#055---documentation-and-screenshots) |
| 0.6.x | Update channels and project refactoring | [0.6.0](#060---update-channels) · [0.6.1](#061---project-refactoring) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.5.1 - Workspace layout

**DONE**

### Pane layout and dividers

**DONE**

- Arrange file panes and terminals in a single grid with uniform spacing and aligned dividers. Use [GPUI Kit Grid Layout](https://gpui-kit.com/component/grid-layout/) as a reference. Panes must fill the workspace. Reject drops that would leave a gap and restore the original layout on release.
- Where four panes meet, dragging a divider should move the whole line and resize all four panes by default. Allow the lower-right pane to grow leftward or upward by dragging its left or top edge.
- Briefly hold the left mouse button before dragging to highlight and move only the divider segment between two panes. Use the same hold gesture as for the context menu in right-button selection mode. When the segment comes close to the adjoining divider, snap them back into alignment to restore the four-way junction.
- Highlight the full connected line on hover along either axis, regardless of split order. Snap separated segments on a fresh drag without a hold, including after reopening the layout.

- [x] Windows - 0.5.1, with the vertical toolbar enabled, moved both lines of a four-pane grid and snapped a held segment back into place. A drop in a gap and Escape preserved the layout. Splitting during a drag kept the new pane. After restoring the layout, dragged the opposite half without holding. The segments snapped together and each line lit up in full on hover.
- [x] Linux - 0.5.1, with the vertical toolbar enabled, moved both lines of a four-pane grid and snapped a held segment back into place. A drop in a gap and Escape preserved the layout. Splitting during a drag kept the new pane. After restoring the layout, dragged the opposite half without holding. The segments snapped together and each line lit up in full on hover.
- [x] macOS - 0.5.1, GPUI tests moved both dividers in a four-pane grid with the vertical toolbar enabled. Dropping in a gap and pressing Escape preserved the layout. After reopening it, dragging the opposite segment without a hold snapped the dividers back into line and restored full hover highlighting.

### Smooth scrolling for tabs and drive tiles

**DONE**

- Scroll the tab strip continuously with the wheel or trackpad, like the drive strip. Avoid jumping by whole tabs. Keep selection, reordering and drop targets aligned with the visible tabs.
- Give both strips the same thin overlay scrollbar. It should grow slightly on hover without taking up layout space.
- Show a subtle shadow at each edge with more items beyond it. Hide the corresponding shadow at the start or end and both shadows when everything fits.

- [x] Windows - 0.5.1, wheel and trackpad input moved the strips by pixels. Checked the overlay thumb, selection and reordering of a clipped tab, and the destination folder of a file dropped on it.
- [x] Linux - 0.5.1, wheel and trackpad input moved the strips by pixels. Checked the overlay thumb, selection and reordering of a clipped tab, and the destination folder of a file dropped on it.
- [x] macOS - 0.5.1, GPUI tests scrolled both strips by pixels and checked the overlay thumb on hover. A partially visible tab could be selected and reordered, and dropping a file on it targeted the correct folder.

### System attention requests for background windows

**DONE**

When an event needs the user's attention while they work in another app, ask the OS to signal the relevant Itinavis window without taking keyboard focus. A file conflict waiting for a decision is one possible trigger. Respect system preferences, avoid repeated signals for the same pending event and clear the request when the window becomes active or the event is resolved.

| Platform | Expected signal |
| --- | --- |
| Windows | Flash the window's taskbar button. |
| macOS | Request a bounce of the Itinavis icon in the Dock. |
| Linux | Request attention through the desktop environment or window manager where supported. |

**Verification.** On each platform, trigger the event with Itinavis in the background. Typing should continue in the foreground app. Return to the affected window and check that the signal stops. Repeat with that window active and check that no signal is requested.

- [x] Windows - 0.5.1, `native_transfer_attention` created a copy conflict in a background window, issued a taskbar request and kept the other window active. Activation or cancellation cleared the request. The active window issued none.
- [x] Linux - 0.5.1, the same native test under X11/Openbox set the urgency hint without changing focus, cleared the request on activation or cancellation and skipped the active window.
- [x] macOS - 0.5.1, each of two background copy conflicts with **Ask each time** issued one AppKit request. The Dock log recorded both signals. Typing continued in another app. Returning to the window or cancelling cleared the request. A foreground conflict issued none.

### Rectangle selection in every file view

**DONE**

Allow selecting a group of files and folders by dragging from empty space in a file pane. Support all views, including lists and tiles, on Windows, macOS and Linux.

- Start the rectangle only with the left mouse button on empty space. Update the selection as the rectangle grows or shrinks. On release, hide the rectangle and keep the selected items marked.
- Keep dragging files from an item and preserve the configured right-button behavior for context menus and marking.

- [x] Windows - 0.5.1, dragged from empty space in the detailed and brief lists, both icon sizes and the gallery. Shrinking from four items to one updated the marks and byte count. The mark remained after release.
- [x] Linux - 0.5.1, dragged from empty space in the detailed and brief lists, both icon sizes and the gallery. Shrinking from four items to one updated the marks and byte count. The mark remained after release.
- [x] macOS - 0.5.1, GPUI tests shrank the rectangle from four items to one in both lists, both icon sizes and the gallery. The marked byte count updated and the last item stayed marked after release.

### Retry saving file associations after a rollback

**DONE**

Allow another save immediately after a settings rollback, even when another process still holds a duplicate of the lock file handle. Keep concurrent saves blocked until the first change is complete and preserve edits made outside Itinavis.

- [x] Windows - 0.5.1, all eight association tests passed. A second save was blocked during the change and succeeded immediately after rollback with a duplicate handle still open.
- [x] Linux - 0.5.1, reproduced `WouldBlock` after rollback with a duplicate handle. All eight association tests passed after explicitly releasing the lock.
- [x] macOS - 0.5.1, all eight association tests passed. A concurrent save was blocked until rollback and succeeded immediately afterward while a duplicate handle remained open.

### Restoring the main window after restarting on Windows

**DONE**

On Windows, the main window can once again reopen at a smaller size after it was closed while filling the screen. Restore the last display, position, size and maximized state independently of tab restoration. On macOS, restoration appears to work as expected.

**Verification.** On Windows, repeat both cases with tab restoration enabled and disabled.

- Maximize the main window using the title bar button, close it and start Itinavis again. The window should reopen maximized on the same display.
- In windowed mode, drag the edges to fill the work area, close the window and restart Itinavis. It should reopen in windowed mode at the same position and size.

- [x] Windows - 0.5.1, in debug and release builds launched with `SW_SHOWNORMAL`, the maximized window reopened maximized on the same display. Restoring down recovered its original bounds. A 3840 × 2088 window filling the work area kept its position, size and windowed mode. Both cases passed with tab restoration on and off.

### Reopen closed folders in reverse order

**DONE**

On macOS, the start screen shows `⌥⌘T` for **Reopen closed folder**. It also accepts `⇧⌘T`, but once a tab is open the same shortcut can split the pane. Repeated attempts can open the same folder in new panes instead of stepping through the closed tabs.

- Use `⇧⌘T` (Command+Shift+T) for **Reopen closed folder** on macOS, both with and without open tabs. Keep the shortcut independent of the setting that swaps tab and pane shortcuts. Keep **Split side by side** available separately. Match shortcuts in menus, help and the start screen. Preserve existing Windows and Linux shortcuts.
- Share one history per window between the start screen, menus and keyboard shortcuts. Reopen the most recently closed local folder as a tab in the active pane. Create the first pane only when the window is empty. Consume one history entry per successful restore and stop when the history is empty.

**Verification.** In a fresh macOS window, close folder tabs `A`, `B` and `C` in that order. From the empty window, press `⇧⌘T` four times. The first three presses should open `C`, `B` and `A` in one pane. The fourth should leave the layout unchanged. Repeat with another pane open and alternate between the menu and the shortcut.

- [x] macOS - 0.5.1, four presses of `⇧⌘T` restored `C`, `B` and `A` in one pane and stopped. `⌥⌘T` split the pane. Alternating the menu and shortcut restored both folders in the active pane. The shortcut test also passed with tab and pane keys swapped.
- [x] Windows - 0.5.1, in the GPUI test, `Ctrl+Alt+T` reopened `C`, `B` and `A` in one pane and stopped. `Ctrl+Shift+T` split the pane.
- [x] Linux - 0.5.1, in the GPUI test, `Ctrl+Alt+T` reopened `C`, `B` and `A` in one pane and stopped. `Ctrl+Shift+T` split the pane.

### Keep dialogs below the macOS title bar

**DONE**

When the main window gets smaller, a modal dialog can slide under the red, yellow and green window controls. Keep the dialog within the area below the title bar as the window resizes. Leave the system controls visible. If space runs out, scroll the dialog content and keep the title and action buttons in reach.

**Verification.** On macOS, open **Settings**, reduce the window height to the minimum and enlarge it again. Repeat with the window already small when opening the dialog. The title and buttons should stay clear of the system controls, and the last setting should remain reachable.

- [x] macOS - 0.5.1, **Settings** stayed below the title bar when resized to 760 × 480, reopened at that size and enlarged again. **Tabs and shortcuts** scrolled to the last row while the actions stayed visible.

### Servers and commands sidebar in an empty window

**DONE**

When **Servers and commands sidebar** is enabled, keep the left strip with **Server list** and **Saved commands** visible before the first tab opens and after the last tab closes. Currently the strip disappears when the server list closes, and saved commands are missing from the empty window.

Clicking a button again should close only its list. Keep both buttons in place. Allow users to browse and edit commands without opening a tab. Keep **Insert into draft** unavailable until there is a suitable input field.

- [x] macOS - 0.5.1, both buttons stayed visible on startup, after closing the last tab and after hiding each list. Editing and saving a command worked without tabs. **Insert into draft** was disabled until a folder with command input opened and disabled again on close.
- [x] Windows - 0.5.1, GPUI kept both buttons when toggling the lists and closing the last tab. Editing and saving changed the command on disk. Insertion required an input field.
- [x] Linux - 0.5.1, GPUI kept both buttons when toggling the lists and closing the last tab. Editing and saving changed the command on disk. Insertion required an input field.

### File actions in the pane where they apply

**DONE**

Keep the left edge for **Server list** and **Saved commands**. When the vertical toolbar is enabled, show it between two side-by-side panes. In other layouts, make its actions available in **Tabs and pane actions** for the chosen pane without adding another column. Preserve the configured order and shortcuts.

- [x] macOS - 0.5.1, with the vertical toolbar enabled, no extra column appeared on the left. The right pane menu offered `F5` through `F8`. GPUI tests verified single, stacked and grid layouts, the new folder dialog in the chosen pane and the toolbar between two columns.
- [x] Windows - 0.5.1, GPUI showed the toolbar only between two columns. The pane menu offered `F5` through `F8` in a single pane and a four-pane grid.
- [x] Linux - 0.5.1, GPUI showed the toolbar only between two columns. The pane menu offered `F5` through `F8` in a single pane and a four-pane grid.

### Edit commands inside Saved commands

**DONE**

Open the editor in place when selecting a command or choosing **New**. Keep the sidebar width and workspace layout unchanged. Return to the same search and page with **Back to commands**.

- [x] macOS - 0.5.1, opening a command from page two and choosing **New** both kept the sidebar width and file pane position unchanged. **Back to commands** returned to page two each time. The GPUI test also verified the pane bounds.
- [x] Windows - 0.5.1, in GPUI, editing a saved command and choosing **New** kept the pinned sidebar and file pane bounds unchanged. **Back to commands** returned to page two both times.
- [x] Linux - 0.5.1, in GPUI, editing a saved command and choosing **New** kept the pinned sidebar and file pane bounds unchanged. **Back to commands** returned to page two both times.

## 0.5.2 - Server management

### Default username and SSH key for new servers

Let users set a default username and SSH key in the application settings. When they choose **Add server** in **Server list**, prefill the new SSH profile with those values. An override in one profile should apply only to that server. Changing the defaults must leave saved profiles untouched.

### Adding a key to the SSH agent after sign-in

On Linux and Windows, offer to add a key to the local SSH agent after a successful sign-in with that key if the agent is already running. This lets users reuse it for later connections. Declining should leave the current session and the agent's keys unchanged.

**Verification.** On Linux and Windows, sign in with a key while the agent is running with no keys loaded. Decline the offer and check that the agent stays empty. Accept on the next sign-in and check that the key appears. With the agent stopped, no offer should appear.

### Terminal profiles when importing sessions from XML

The importer currently copies appearance settings into each connection without saving the named terminal profile for reuse. Preserve how each session gets its appearance and respect the fields selected in **Import settings**.

- If a session uses a named terminal profile, copy it once to **Terminal profiles** under its original name. Assign that copy to every imported server that used the profile and make it available to other servers.
- Keep manual settings under **Individual overrides** for that server. Do not create or assign a profile just because the values match.

**Verification.** Import two sessions that share a named terminal profile and a third with the same appearance set manually. Check that the first two share one copy under the original name and the third has only manual overrides.

### Visible branches in the server tree

In **Server list**, indentation alone makes it hard to tell which folder contains a server. Follow the [tree mockup](docs/images/roadmap/sidebar-trees.webp) for both servers and saved commands.

- Use consistent indentation, folder icons and disclosure arrows. Draw fine vertical lines with short branches to the children of each folder. End each line at its last visible child. Give servers and commands distinct icons.
- Update the lines when filtering or collapsing a branch. Keep checkboxes aligned and preserve group selection, keyboard navigation, context menus and the optional username and address line.

**Verification.** Expand two nested folders, each with a server of the same name. Search for that name, then collapse one folder. In both themes the remaining server should be easy to trace to its parent, with no stray lines.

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
- **Reset appearance** - restore the default terminal appearance for one or more selected servers in a single action.
- **Search and tree view** - find, find next, expand or collapse all folders, refresh, sort the tree and toggle profile descriptions.

### Resetting terminal appearance for several servers

A server can keep using a large font after the user reduces the default font size. It may be unclear why this happens. The font size set manually or in the assigned terminal profile takes precedence. Today the user has to open each server’s settings separately and choose **Inherit appearance**.

In **Server list**, let users select the affected servers, right-click any of them and choose **Reset appearance**. Clear the terminal profile assignment and manual appearance overrides for the entire selection. Keep the saved terminal profiles, unselected servers and all other connection settings unchanged.

**Verification.** Set a large font manually on five servers and through a shared terminal profile on two more. Reset all five and one of the two that share the profile. Open new sessions and check that the six selected servers use the default font and follow subsequent changes to its size. The seventh should still use the large font from the shared profile.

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

### Signature checks before publication

**CHECKING**

- [ ] Release host - once the 0.5.0 tag and builds are ready, run `uv run packaging/distribute.py verify v0.5.0` and look for `4 update signatures`. During the release, confirm that `publish` verifies the GitHub draft automatically before making it public.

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
