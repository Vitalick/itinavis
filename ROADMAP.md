English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md). The [UI style reference](docs/STYLE_REFERENCE.md) explains how to use the mockups while preserving existing features.

| Series | Focus | Releases |
| --- | --- | --- |
| 0.5.x | Settings, tools and documentation | [0.5.4](#054---settings-and-tools) **DONE** · [0.5.5](#055---documentation-and-screenshots) |
| 0.6.x | Update channels and project refactoring | [0.6.0](#060---update-channels) · [0.6.1](#061---project-refactoring) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |
| 0.8.x | Docker integration | [0.8.0](#080---docker-in-the-file-manager) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.5.4 - Settings and tools

**DONE**

### UAC prompt for all-users updates on Windows

**DONE**

In Windows Sandbox, installing the 0.5.2 and 0.5.3 test MSIs as SYSTEM preserved the installation folder, shortcuts and SSH plugin.

- [x] Windows - 0.5.4 debug, verified the MSI scope and package argument, signature rejection and portable rollback.
- [x] Windows - the in-app update from 0.5.2 to 0.5.3 displayed the UAC prompt. Declining cancelled the installation and reopened 0.5.2. Approving installed 0.5.3.

### Special symbols and emoji in the macOS terminal

**DONE**

When a font lacks the branch symbol, draw a stem with one branch in the same terminal cell. A block cursor is filled when the terminal has focus and outlined when focus leaves it.

- [x] macOS - 0.5.4 debug, compared the same zsh prompt and Git directory with Terminal using SF Mono Terminal 11. The branch, separators and emoji occupied the expected cells. Checked the fallback with Menlo at 11, 16 and 20 px and the cursor on blur and refocus.

### Finding a settings page

**DONE**

In the dark theme, headings such as **Application** are easy to miss. In the light theme, adjacent groups of controls blend together. Use the [light](docs/images/roadmap/terminal-font-light.webp) and [dark](docs/images/roadmap/terminal-font-dark.webp) mockups to try the layout with all settings present. Compare how easily users can find a page and tell which controls belong together before implementing the layout.

- Review every page in **Application**, **Extensions**, **File panes** and **Tools**. Group pages by the task they support. Move **Terminal** from **Tools** to **Application**. Keep search results and direct links to settings working after the move.
- Give group headings more contrast and space above them. Indent pages, use recognizable icons beside their names and distinguish the selected page from keyboard focus. Keep group headings visible in search results.
- On the page itself, align labels and controls. Separate groups with spacing and distinct backgrounds. For example, **Terminal font**, **Style** and **Spacing** should be easy to tell apart in either theme.

**Verification.** In a narrow window in both themes, find **Application > Terminal** by browsing, then search for `Font` in English or `Шрифт` in Russian. Clear the search. Check that the selected page and its parent group remain easy to identify in both languages.

- [x] Windows - 0.5.4 debug, found Terminal under Application, searched and cleared Font in English and Russian. Group and selection stayed visible at 800×640 in both themes.

### Compact controls in settings

**DONE**

Use the button palette, corner radius, border and soft shadow for segmented controls and input fields across the app. Keep the chosen option, keyboard focus and disabled fields distinct in both themes.

Use the same icon and selection conventions in settings and the editor toolbar. Start with **Terminal profiles > Font > Style**. Try a row of independent buttons for **Italic**, **Underline** and **Strikethrough**. Give each a styled letter, a short label and a checkmark when enabled. Show the combined effect in the preview. Keep font weight separate.

Keep **Smooth text** as a separate checkbox below the style buttons. Preserve size, weight, spacing and all other controls even when a mockup omits them. Apply the same conventions to other groups where icons help users recognize the choices. Give each button an accessible name and a visible keyboard focus indicator.

- [x] Windows - 0.5.4 debug, combined all three styles, checked the preview and verified Apply and Cancel with separate weight and smoothing controls.
- [x] macOS - 0.5.4 debug, checked the shared fill, borders and shadows of buttons, input fields and selectors in both themes. The search field retained keyboard focus.

### Search and samples in the terminal font picker

**DONE**

On Windows, the list currently shows only font names. In **Terminal profiles > Font**, let users search installed monospaced fonts by part of the name. Show a sample beside each name in that font, using the same text throughout, for example `0O 1Il Aa {} ->`. Mark the current font and update the terminal preview on selection.

Keep **System monospace** available and retain **System fonts…** on macOS. Clearing a search or dismissing the list without choosing a font should leave the selection intact.

**Verification.** On Windows with several monospaced fonts installed, compare two samples, search for a name with no matches and clear the search. Choose a different font, check the preview and cancel the settings changes. Reopen the profile and check that the original font is selected.

- [x] Windows - 0.5.4 debug, D3D11 showed installed font samples. Checked no matches, clear, Esc, selection, preview and cancellation on reopening.
- [x] Linux - 0.5.4 debug in Docker with Xvfb, verified installed X11 font families, filtering, preview and cancellation.
- [x] macOS - 0.5.4 debug, checked monospaced samples against AppKit. Selecting Fira Code 18 in System fonts… changed the preview. Cancel restored Menlo 11 and the original preview.

### Consistent sidebar controls and multiple saved commands

**DONE**

Give **Saved commands** and **Server list** matching controls for creation, import, selection and deletion. Put the import and management buttons in the server header so users can find them without scrolling. Beside the selection count, repeat the SSH, paired connection and SFTP icons from each row.

- Place **Show selection checkboxes**, **Select all**, **Clear all** and the trash button above the list. Use the same double checkmark and eraser as in **Recipients**, with tooltips when the labels do not fit. Show the selection count. Let users select individual commands, ranges and entire folders. During a search, **Select all** and the header checkbox select all matches, including those in collapsed folders.
- The trash button and `Delete` should show one confirmation listing all selected commands with their folder paths. Delete only those entries. Selecting commands must never run them or insert them into a draft.
- Use the same selection to pin or unpin multiple commands at once.

- [x] Windows - 0.5.4 debug, tested folder, range and search selection with checkboxes hidden and shown, bulk pinning, cancel and Delete. The two trees aligned in D3D11 and the three launch buttons opened only the selected profiles in the requested modes. Checked that the two selection buttons share icons and labels with the recipient picker and stay on one row at minimum width.

### Number tab panes by position

**DONE**

Fit the pane number inside the existing drag handle to the left of the tabs. Keep the handle and tab strip the same size and preserve dragging. Show the same number in **Recipients** so users can match each group of terminals to its pane.

Start numbering at one in the top left of each window and continue left to right, row by row. In a four-pane grid the top row is **1, 2** and the bottom row is **3, 4**. Recalculate the numbers without gaps when panes are added, closed, moved or swapped. Keep recipients tied to the selected terminal sessions even when their pane numbers change.

When dragging a tab, show its icon, protocol badge and title under the pointer. Hide the original until drop or cancellation. When dragging a whole pane, show miniature tabs and the pane number instead of the active tab title. Show green badges for ready tabs, including after reconnecting.

- [x] Windows - 0.5.4 debug, verified the numbers after swapping and closing panes, drag previews, cancellation and status colors. Recipients kept the same sessions.

### Move tabs between windows

**DONE**

Keep tabs under the pointer along the strip. Above a pane, round all corners and show the icon, full protocol badge and title even when dragging from a compact strip. Hide the active stripe and recipient underline on floating tabs. Outside, show the full Itinavis window with the grabbed tab under the pointer. Dragging the only tab moves its window. On entering another window, hide the moving window and show only a floating tab. Restore the window on leaving or cancellation. Allow drops into a manually opened empty window. Close the empty source only after a successful transfer and checks for unsaved work.

- [x] Windows - 0.5.4 debug, verified return, cancellation, multi-tab order and terminal identity. Native Win32 tests covered captured input, dropping into an empty window, source closure and moving a window by its only tab.
- [x] Linux - 0.5.4 debug in Docker with Xvfb, verified preview opening and cancellation, moving an X11 window by its only tab and returning the same pane to the original window.
- [x] macOS - 0.5.4 debug, verified the full window and pointer alignment with both strip positions in AppKit. The source disappeared over another window, leaving a floating tab. Moving out and pressing Esc restored the window. Both fast and delayed release preserved the original pane.
- [x] Windows - 0.5.4 debug, verified the full Win32 preview with the tab under the pointer on both top and bottom strips. Only the floating tab remained over the destination. Mouse capture held, leaving and Esc restored the window, and dropping moved the original pane and closed the empty source.
- [x] Linux - 0.5.4 debug in Docker with Xvfb, verified alignment on both strips and the floating tab over the receiver. The X11 source stayed mapped with the pointer grabbed while hidden. Leaving and Esc restored it. Releasing moved the same pane and closed the empty source.

### Choose command recipients from the tab strip

**DONE**

Underline only the titles of recipient tabs at every width. Hide file and terminal icons together across a strip. Let the status dot on a compact terminal tab toggle the recipient.

The current **Direct input to selected tabs** action also switches the input mode. Let the command bar alone control whether users edit a draft or send keystrokes directly. Choosing recipients must leave the mode and draft intact and send nothing.

- Replace that tab context menu action with **Send commands here**. Target the eligible terminals in the selected tabs of that pane. Selecting tabs alone keeps the current recipients.
- Right-click the numbered drag handle to choose **Send commands here** for the whole pane. Use the same selection behavior as the pane checkbox in **Recipients**. Skip file tabs and disconnected or locked terminals.
- Remove the keyboard button and the **×** with the selection count to the right of the tabs. Keep **Clear tab selection** in the context menu, the recipient indicators on individual tabs, their close buttons and the **+** button.

- [x] Windows - 0.5.4 debug, tab and handle menus skipped ineligible tabs, preserved the draft and kept direct input paused. Checked synchronized icons and dot selection.
- [x] macOS - 0.5.4 debug, verified that only the recipient title is underlined with full icons and compact dots, with the strip at the top and bottom.

### Command recipient picker

**DONE**

Long names in the header and large buttons take up several lines. In the open **Recipients** menu, show only the selected terminal count in the header, for example **4 terminals**. Update the count whenever the selection changes. Show each name once in the list below.

- Group **Active**, **Visible**, **Select all** and **Clear all** together. Show icons and labels for the two bulk actions where they fit. **Active** starts pressed and selects only the current terminal. The first manual pick replaces that default and releases the button. Further picks change only the requested recipients. Press **Active** to reset to the current terminal. Keep **Send commands here** in the tab context menu.
- Use the same tree as the server and saved command lists. Each pane is a collapsible folder with terminal icons and branch lines. Show the count beside the pane number, for example **Pane 2 · 2 of 4**. The pane checkbox should distinguish all, some and no terminals selected. Collapsing a pane preserves its selection. Keep the recipient-specific selection buttons above the tree.
- Align checkboxes and terminal names in two columns under each heading. Use compact rows, a checkmark and background highlight for selected rows, and an outline for keyboard focus. Keep full names accessible even in a narrow window.
- Scroll only the list. Below the tree, show two button groups. Choose **Enter** or **Ctrl+Enter** (**↩** or **⌘↩** on Mac) and **All at once** or **One at a time · 150 ms**. Show each selected button pressed and slightly mute the other label. Remember the delivery order across restarts. Apply the delay only to complete commands. Explain that commands go to all selected recipients.

**Verification.** In a four-pane window, open four terminals with long names in pane 3. Leave text in the draft, clear the recipient selection and select all of pane 3 from its handle. Narrow the window and check that **4 terminals** and the entire button group remain visible. Swap panes 2 and 3, then close pane 1. The numbers on the handles and in the picker should match. The same four sessions should remain checked and the draft should stay in the input field. Separately, change recipients from the tab menu while direct input is paused and check that it stays paused.

- [x] Windows - 0.5.4 debug, verified pane selection while collapsed, keyboard focus, long names, unchanged drafts and restored delivery order. Checked the tree in D3D11 in both languages and both themes. The double checkmark and eraser had the same labels in all three lists.
- [x] macOS - 0.5.4 debug, checked both button groups in English and Russian in both themes. Switching between ↩ and ⌘↩ and changing the delivery order kept labels in place. With three local test sessions, only the two chosen terminals received the first command. After pressing Active only the current terminal received the next one.

### Choose what to import from SecureCRT XML

**DONE**

Open **Import settings** from the main menu to choose between `wincmd.ini` and SecureCRT / SecureFX XML. Keep `sessions.toml` migration available in settings. The server list offers only SecureCRT / SecureFX XML and undo.

The import preview lets users select individual servers, but a single checkbox controls all saved commands. Before importing, let users enable or skip each section independently and choose what to include within it.

| Section | What users can select |
| --- | --- |
| Servers | Individual servers, folders or the entire tree. |
| Saved commands | Individual commands, folders or the entire library. Show each command's text before import. Save commands without running them. |
| Settings | Groups of supported settings or individual options, such as the terminal font and colors. Keep the existing per-server overrides. |

Show the selection for each section in the import summary. Allow a commands-only import even when some servers need attention. Leave unchecked settings unchanged.

- [x] Windows - 0.5.4 debug, opened INI, XML and TOML from Import settings. The server header offered XML and undo. Imported only a nested command and kept unchecked profile settings unchanged.

### Resolve name conflicts and choose a sign-in method per server

**DONE**

The importer currently skips a server if its name is taken in the destination folder. It adds a number to a command name if the text differs. Let users resolve each conflict in the preview.

- For either a server or a command, show the destination folder and let the user rename or skip the incoming entry. Check the new name against saved entries and other selected entries in that folder. Keep existing entries intact and avoid duplicating identical commands.
- If the XML specifies an unknown SSH sign-in method, let the user choose a method in **Details** for that server alone, even if it also needs a new name. Keep the separate option to apply a method to multiple selected servers.

**Verification.** Start with a saved server named `Web` and a command named `Status`. Open an XML file containing `Web` and `DB` with unknown sign-in methods and a `Status` command with different text. Rename the incoming `Web` and `Status`. Choose a method for the renamed server and check that `DB` still needs a choice. Deselect `DB` and finish the import. Both renamed entries should appear alongside the originals. The importer should skip `DB`.

- [x] Windows - 0.5.4 debug, renamed Web and Status, set sign-in for Web only, skipped DB and kept both originals.

### Text editor toolbar

**DONE**

Long rows of text buttons take space away from the document when they wrap. Before implementation, compare how rich text editors group actions, show active modes and handle limited space. Mock up **Preview** and **Edit** at wide and narrow widths. Keep the mode switch in the same place in both views.

- Make the top toolbar more compact. Use familiar icons for common actions such as saving, undoing and searching. Keep short labels where an icon alone could be ambiguous. Show the command name and keyboard shortcut in each tooltip.
- Group file actions, editing, search and version comparison. Use consistent icon sizes and spacing. Make toggles such as **Wrap lines** show their state even without color. In narrow panes, keep frequent actions visible and move secondary commands into a **More** menu. Restore them without duplicates when the pane widens.

- [x] Windows - 0.5.4 debug, D3D11 rendered both languages at eight window widths from 640 to 2360. The mode controls stayed in place. Wrap, undo and search worked after resizing.

### Disk usage analyzer

**DONE**

- Choose one name for the analyzer in each language and use it in menus, tabs, the plugin list, plugin settings and the user guide. For example, the Russian interface currently uses “Анализ места” in the menu and “Использование диска” in the plugin list.
- Add **Rescan selected folders** to the context menu in the analysis results. Let users select one or more folders at any depth and rescan only those folders and their contents. Refresh the size map, file and folder counts, and totals for all parent folders up to the scan root. Keep the results for other branches and the user's place in the tree.

**Verification.** Change files in two branches, rescan those folders, then compare the counts and sizes with a full scan. On APFS, include a directory reachable through two paths and check that it still counts once.

- [x] Windows - 0.5.4 debug, two changed branches matched a full scan. An unmarked branch, zoom and cursor were preserved.
- [x] Linux - 0.5.4 debug in Docker, checked Unix directory identities. Two paths to the same folder counted once, while separate folders with hard links remained distinct.
- [x] macOS - 0.5.4 debug on APFS, rescanned two changed branches via `/System/Volumes/Data`. The tree matched a full scan via `/private` with 7 bytes, 2 files and 4 folders. The shared directory counted once.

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
