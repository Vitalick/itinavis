English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

| Series | Focus | Releases |
| --- | --- | --- |
| 0.4.x | Confirmation and terminal settings | [0.4.6](#046---confirmation-and-terminal-settings) **CHECKING** |
| 0.5.x | Installation, updates, workspace, connections, editor and disk usage | [0.5.0](#050---installation-and-updates) · [0.5.1](#051---workspace-layout) · [0.5.2](#052---server-management) · [0.5.3](#053---terminal-controls) · [0.5.4](#054---editor-and-disk-usage-improvements) · [0.5.5](#055---documentation-and-screenshots) |
| 0.6.x | Update channels and project refactoring | [0.6.0](#060---update-channels) · [0.6.1](#061---project-refactoring) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.4.6 - Confirmation and terminal settings

**CHECKING**

- [x] Windows 11 - 0.4.6 passed 989 workspace tests and seven additional tests with loopback OpenSSH, including PowerShell and SSH scrollback. All 20 external plugins were ready.
- [x] Linux - 0.4.6 on Debian 12 under X11 in Docker passed 961 workspace tests and six loopback OpenSSH tests. All 18 external plugins were ready.
- [x] Windows 11 and Linux - 0.4.6 passed 22 packaging tests, including a check for every local screenshot linked from both installed guides.
- [x] macOS 26.3.1 (Apple silicon) - on `baa95f5`, `cargo test --locked --workspace --all-features` passed 971 distinct tests, including all six new terminal tests. They covered SSH profile settings, encoding changes, wrapped selections and prompt position after resizing. The suite marked 38 tests as ignored.
- [x] macOS - `baa95f5` passed all 23 packaging tests, including the native AppKit check for the Applications alias and verification of all screenshots linked from the installed English and Russian guides.
- [x] macOS 26.3.1 (Apple silicon) - 0.4.6 passed 966 workspace tests and 23 packaging tests, including Foundation and AppKit. **Settings > Plugins** showed all 18 external modules loaded, including SSH and SFTP.
- [x] macOS - 0.4.6 passed six additional tests against an isolated local OpenSSH server. They covered port forwarding, output on disconnect, SSH channel modes, SFTP transfers and deletion confirmation. Verified the preview DMG, its checksum and the app’s ad hoc signature.

### Dim inline suggestions from command history

**DONE**

In PowerShell, the suggested suffix from command history blends into the typed text in the light theme and looks even brighter than the input in the dark theme. Honor reduced intensity (`SGR 2`) and its reset (`SGR 22`) when rendering text from any shell. PowerShell suggestions should appear muted gray and remain readable. Preserve colors that shells set explicitly. Once accepted, the text should use normal command highlighting.

**Verification.** In both light and dark themes, run `echo itinavis-history`, then type only `echo itin`. Compare the suggested `avis-history` suffix with another terminal using the same shell settings. Accept the suggestion, then repeat and dismiss it. In both cases, subsequent input should appear at normal intensity.

| Shell | Test setup | Rendering before the fix |
| --- | --- | --- |
| PowerShell on Windows | PSReadLine 2.4.5 with inline history predictions (`History`, `InlineView`) | The terminal receives the dim attribute but drops it when rendering. |
| Bash on Linux | History suggestions via `ble.sh` | The suggestion has distinct text and background colors. |
| Zsh on Linux | History suggestions via `zsh-autosuggestions` | The suggestion appears gray in both themes. |

- [x] Windows 11 - 0.4.6 received the PSReadLine 2.4.5 inline history sequence through ConPTY. Rendering tests verified dim text and the return to normal intensity in both themes.
- [x] Linux - on Debian 12 with `ble.sh` in Bash and `zsh-autosuggestions` in Zsh, the suggested suffix stayed distinct from typed text in both themes. The 0.4.6 tests covered SGR 2 and 22.
- [x] macOS - in 0.4.6 Zsh showed a readable gray `avis-history` on both light and dark backgrounds. Accepting it with **Right** or clearing the line with **Ctrl+U** restored normal intensity. Tests covered SGR 2 and 22.

### Reason a terminal session ended

**DONE**

An unexpected disconnect can leave the user with only “Shell disconnected”. Keep an explanation of why the session ended in the terminal tab alongside its last output.

- When the shell exits, show the exit code and distinguish a normal exit from an error. If a signal terminated the process, name it when known.
- When a connection drops, show the reported reason, such as a timeout or a disconnect initiated by the server. If the cause is unknown, identify what closed and which details are missing, for example “SSH channel closed. The server provided no reason or exit code.”

**Verification.** Run `exit 0` and `exit 7` in separate local sessions. The first should indicate a normal exit and the second an error with code `7`. In a test SSH session, compare a shell exit with a connection loss that provides no exit status. After the disconnect, keep the last output visible and show the available details about the connection loss.

- [x] Windows 11 - 0.4.6 showed the exit code for local shells. On loopback OpenSSH, `exit 23` reported code 23. After a connection loss, the last output remained visible and the exit code was unknown.
- [x] Linux - 0.4.6 distinguished normal exit, error and signal. The OpenSSH test preserved the final line when the connection dropped.
- [x] macOS - in 0.4.6 separate local tabs retained `final-output` and distinguished exit codes 0 and 7 from signal 9. OpenSSH returned 23 on exit. Interrupting the connection preserved `last-output` without an exit code.

### Confirmations for closing a tab, closing a window and quitting

**DONE**

Itinavis currently asks for confirmation each time users click × on a terminal tab or close a window with active sessions. In **Settings > Tabs and shortcuts**, let users turn three prompts off and back on independently. Keep all three enabled by default.

| Setting | When it applies |
| --- | --- |
| **Confirm closing a tab** | Closing one tab. Keep the separate confirmation for closing several tabs together. |
| **Confirm closing a window** | Closing one window while other Itinavis windows remain open. |
| **Confirm quitting the application** | Closing the last window or choosing **Quit Itinavis**. Ask once when quitting, even with multiple windows open. |

Add a **Don't ask again** checkbox to each of the three dialogs. If the user ticks it and confirms the action, disable only that prompt. Keep the choice across restarts. Cancelling leaves the setting unchanged.

Preserve the protections for pinned tabs and locked terminals. Even with window or quit confirmation disabled, warn separately before discarding unsaved edits or cancelling unfinished transfers.

**Verification.** On macOS, open two windows with active SSH sessions. Disable window close confirmation and press `⌘Q`. The quit prompt should appear once. Tick the checkbox and cancel. Both windows should remain open and pressing `⌘Q` again should bring back the prompt.

- [x] Windows 11 and Linux - 0.4.6 GPUI tests verified independent prompts, cancellation, persistence, the separate multiple-tab prompt and protections for pinned tabs, locked terminals, unsaved edits and active transfers.
- [x] macOS - in 0.4.6 with two SSH windows and window confirmation off, **⌘Q** showed one prompt. After ticking **Don't ask again** and pressing **Esc**, both shells kept their process IDs. **⌘Q** showed a single prompt again.
- [x] macOS - in 0.4.6 GPUI verified that each [close action](docs/USER_GUIDE.md#close-confirmations) saves its own choice and preserves the safeguards for multiple tabs, pinned tabs, locked terminals, unsaved edits and transfers. After an application restart all three saved choices appeared in settings. Re-enabling them restored the quit prompt.

### Focus the close confirmation in an inactive window

**DONE**

Clicking the red close button in an inactive macOS window can show the confirmation while another app still has keyboard focus. When a user clicks the window's close button and confirmation is required, activate that Itinavis window and focus the dialog immediately. Keep the existing confirmation settings and return focus to the previous control on cancellation.

**Verification.** On macOS, leave a session open, switch to another application and click the red close button without first activating Itinavis. Press `Esc` immediately. The dialog should close and the session should remain open. Repeat with two Itinavis windows and check that only the targeted window receives focus. Check the equivalent title bar action on Windows and Linux.

- [x] Windows 11 - in 0.4.6 with two CMD windows, `WM_CLOSE` activated the requested window and its dialog. **Esc** dismissed the dialog and kept both sessions open.
- [x] Linux - on Debian 12 under X11, closing an inactive window focused its dialog. After **Esc** the terminal accepted input again. The 0.4.6 GPUI tests also verified focus restoration.
- [x] macOS - `fed6ee6`, manual verification passed. Closing an inactive window focused the dialog. **Esc** preserved the session and restored focus, including with two windows.

### Confirming permanent deletion with the keyboard

**DONE**

After pressing `F8` or `Delete`, users currently have to tick a checkbox to confirm permanent deletion. Remove that requirement.

- Show the dialog by default and list the affected files and folders. Make the **Confirm** button and the warning that deletion cannot be undone prominent. Once the list is ready, focus **Confirm** so a single press of `Enter` confirms deletion. `Esc` cancels.
- Add an optional **Don't ask again for permanent deletion** checkbox, initially unchecked. Let users reach it with `Tab` and toggle it with `Space`. Save the choice only when they confirm.
- Add **Confirm permanent deletion** to **Settings > Transfers and deletion**. Selecting **Don't ask again** turns this setting off. Users can turn it off or back on in settings. Save the choice across restarts.
- When confirmation is off, skip the dialog for permanent deletion. Keep the current choice of deletion method and the preflight checks. If moving items to the trash fails, stop the operation.

**Verification.** On an SFTP server without trash support, select a disposable test file, press `F8`, tick the checkbox and press `Esc`. The file should remain and the next attempt should still prompt. Tick the checkbox again and confirm with `Enter`. After restarting Itinavis, press `F8` on another test file. It should be deleted without a prompt. Turn confirmation back on in settings and check that the prompt returns.

- [x] Windows 11 and Linux - 0.4.6 with loopback OpenSSH verified **Tab**, **Space**, **Esc**, **Enter**, persistence and restoring the SFTP prompt. Preflight still ran with confirmation off.
- [x] macOS - in 0.4.6 on loopback SFTP, **F8**, **Tab**, **Space**, **Esc** kept the file and prompt. Repeating with **Enter** deleted the file and saved the choice. After restarting, **F8** deleted a second test file without prompting. Re-enabling confirmation restored the prompt for a third file.
- [x] macOS - in 0.4.6 **F8** offered the trash for a local file. With `.Trash` unavailable in a temporary home folder, the operation stopped and the file remained in place.

### Default terminal font size

**DONE**

On macOS, large terminal text can leave too few rows and columns visible. Users need a shared font size with optional overrides for SSH.

- Keep one **Font size** control in **Settings > Terminal > Terminal profiles > Font**. Let users choose a size from 8 to 96 pixels, preview sample text and restore the default. Save the choice across restarts.
- Apply the size to open and new local and SSH terminals without reconnecting. An explicit size in an SSH profile takes precedence over the server list defaults, which take precedence over the application setting. Show which setting determines the size when an override applies.

- [x] Windows 11 and Linux - 0.4.6 tests checked the 8 to 96 pixel limits, persistence, reset to 14 pixels and the precedence of profile, server list and application settings.
- [x] macOS - before system size detection was added to 0.4.6, the preview followed the 8 and 96 px limits, reset returned to 14 px and 12 px persisted across restart. Open and new tabs showed 10 px from application settings, 15 px from server list defaults and 20 px from the SSH profile. Changing the sizes preserved the SSH shell process IDs.

### Quick font size changes in a terminal tab

**CHECKING**

Let users enlarge, reduce or reset text directly in the active terminal. Show these actions, their shortcuts and the current size in the terminal context menu. Changes apply only to that tab. Reset restores the size from the profile or settings.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Increase font size | `⌘+` or `⌘=` | `Ctrl++` or `Ctrl+=` |
| Decrease font size | `⌘-` | `Ctrl+-` |
| Reset font size | `⇧⌘0` | `Ctrl+0` |
| Adjust with the mouse wheel or trackpad | Hold `⌘` and scroll | Hold `Ctrl` and scroll |
| Pinch on a trackpad without modifier keys | Spread two fingers to enlarge, pinch to reduce | Same on Windows when the trackpad reports the gesture |

After a long `history` listing, fill newly available rows with earlier output when the font gets smaller. Keep the prompt at the bottom when following live output and retain the visible line while reading scrollback. Rewrap long lines to the new width and restore them when the size is reset. Preserve redraws in full-screen programs such as `htop`.

Keep `⌘0` for tab selection on macOS. Handle zoom gestures locally without sending input to the shell or scrolling terminal history. Recalculate rows and columns so the cursor and selection stay aligned with the text.

**Verification.** On macOS, open a local terminal and an SSH tab with a profile-specific size side by side. Reduce the application font size. More text should fit in the local pane while the SSH tab keeps its size. Zoom the SSH tab and reset it. The profile size should return without interrupting the session or changing the local pane.

- [x] Windows 11 and Linux - 0.4.6 tests verified shortcuts, scrolling with a modifier, grid size, selection, cursor position and reset. In a Linux terminal, `stty size` changed from 10 × 112 to 9 × 98 after zooming in and returned to 10 × 112 after reset.
- [x] macOS - `fed6ee6`, scrolling with **⌘** on the trackpad resized only the current terminal. GPUI tested pixel and wheel events in 0.4.6. In the app **⌘=**, **⌘+**, **⌘-** and **⇧⌘0** changed `stty size` from 22 × 46 to 21 × 43, 21 × 41, 21 × 43 and back to 22 × 46. The selection, cursor and local pane stayed intact. **⌘0** selected the tenth tab without resetting its size.
- [x] Windows 11 - in 0.4.6 after 200 lines in CMD, shrinking the font showed earlier lines above the prompt. After enlarging and resetting the grid, lines 180 to 200 appeared once, the colored last line wrapped and the prompt stayed at the bottom. The last line and prompt returned from the alternate screen. Tests kept the selection on the same text through reflow.
- [x] Linux - 0.4.6 on Debian 12 under X11 kept the selection on `1234` in a wrapped line after zooming from 14 to 12 to 21 pixels and resetting. Earlier lines filled the extra space. The last line and prompt returned after resizing in `htop` and pressing **q**.
- [x] macOS - in 0.4.6, after `history 1` in Zsh, reducing the font from 14 to 12 pixels filled the available rows with earlier commands. Long lines wrapped at 24 pixels. Reset kept entry 100 and the prompt at the bottom without further input. After resizing in `htop`, pressing `q` restored the shell history.
- [x] macOS - in 0.4.6 a GPUI test with pinch events for macOS and Windows verified small movements, cancellation, reset, the visible history line and no input in a full-screen application with mouse capture.
- [x] macOS - `fed6ee6`, manual checks passed for pinching in both directions and resetting. Only the selected terminal resized, without scrolling history or sending input.
- [x] Windows 11 - 0.4.6 handled simulated pinch events in both directions in live PowerShell and SSH sessions. **Ctrl+0** restored the original grid. History stayed at the bottom and `echo zoom-ok` ran in both sessions.
- [ ] Windows 11 - the physical gesture is still unverified. On a compatible touchpad, pinch over an SSH tab in both directions. Only that tab should resize without scrolling history or sending input. Reset with **Ctrl+0**.

### Terminal appearance profiles

**DONE**

Pick a preset or save a custom design for the application and individual SSH connections. Preview the background, image, font, spacing, text, selection, normal and bright ANSI colors and cursor together. On macOS use the system terminal font size at first launch and on reset. Keep explicit values and fall back to 14 if unavailable.

Group controls under **Colors**, **Font** and **Cursor**. Users can edit or remove built-in profiles. **Default profiles** restores the original list and clears custom profiles. Users can cancel before applying changes.

- [x] macOS - in 0.4.6 the system font panel changed Fira Code 16 to Menlo 18. Reset restored the deleted Solid Colors profile and the system size of 11. Zoom changed the Zsh grid. The SSH editor test verified applying and cancelling changes in a single dialog.
- [x] Windows 11 - 0.4.6 used the default size of 14 px. CMD displayed Consolas, the selected image, a bar cursor and normal and bright ANSI red. A profile test restored a separate SSH font, image, cursor and ANSI palette without changing the defaults.
- [x] Linux - 0.4.6 on X11 started at 14 px. Applying Liberation Mono at 15 px, a background image and a bar cursor updated the active terminal. Both ANSI reds were visible. The SSH profile kept its own appearance after reload.

### Terminal encodings

**DONE**

Choose which encodings appear in the terminal profile menu. Decode output and encode input for local and SSH sessions. Keep UTF-8 as the default and preserve control sequences and raw recording bytes.

- [x] macOS - in 0.4.6 checked Windows-1251 selection, menu reset and round-trip Cyrillic text with ANSI in a loopback test session.
- [x] Windows 11 - in 0.4.6 the settings test saved IBM866, kept UTF-8 available and restored the default list. A terminal test switched encodings in both directions and preserved the Cyrillic text.
- [x] Linux - in 0.4.6 the SSH profile retained Shift JIS after reload. The terminal test received UTF-8, IBM866 and Shift JIS one byte at a time and preserved the earlier text.

## 0.5.0 - Installation and updates

### Windows installation scope

The MSI currently installs Itinavis for all users. For a new installation, start the wizard without elevation and offer two options before choosing a folder.

| Option | Administrator rights | Default folder |
| --- | --- | --- |
| **Just for me** (default) | Not required | `%LOCALAPPDATA%\Programs\Itinavis` |
| **For all users** | Required | `%ProgramFiles%\Itinavis` |

Show the rights requirement next to each option. Request elevation through Windows User Account Control (UAC) only when the user selects **For all users** and clicks **Next**. On approval, restart the wizard with administrator rights on the same screen, keeping **For all users** selected. If the user cancels the prompt, leave the original wizard open so they can choose **Just for me**.

**Verification.** On a clean system, complete the default installation without a UAC prompt. Check that only the current user sees the shortcuts. Start again on a clean system, select **For all users** and click **Next**. Cancel the prompt, then retry and approve it. Check that the wizard returns to the same screen with the selection intact and that **Next** proceeds without a second prompt. After installation, launch Itinavis from another account.

Run the 0.5.0 MSI over an existing 0.4.x installation for all users. The **Just for me** default applies only to new installations. Check that there is still one copy and that another account can launch the updated version.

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

Add a Windows code signature to the MSI. Until a publicly trusted code signing certificate is available, use a self-signed Itinavis code signing certificate. Sign the MSI before calculating its SHA-256 checksum and generating the update signature. Both must cover the final file.

**Verification.** Build the MSI and open **Properties > Digital Signatures**. Check that the Itinavis signature is present and that Windows validates it on a test PC that trusts the certificate.

### Signed builds

Publish a signature for each update package (DMG, AppImage, portable ZIP and MSI) on GitHub Releases. Before installation, verify the signature against a trusted Itinavis key. If the signature is missing or invalid, keep the current installation and explain why the update stopped.

Verify the signatures of all four packages in the GitHub release draft before publication. For MSI, verify the update signature independently of whether Windows trusts the installer certificate.

### Checking GitHub releases and installing an update in one click

Check [GitHub Releases](https://github.com/Vitalick/itinavis/releases) in the background and notify the user when a newer version is available. One click on **Update** should start the entire process. Itinavis will detect the operating system, CPU architecture and installation type, download and verify the matching package, then launch the updater. The updater will install the new version and restart Itinavis without requiring the user to select a package, unpack files or launch an installer manually.

| Platform | Update method |
| --- | --- |
| macOS | On Apple silicon, download the ARM64 DMG and replace the installed `.app` bundle in place. |
| Linux | Replace the current AppImage with the build for the detected architecture and preserve execute permissions. |
| Windows portable | Extract the portable ZIP and update the application files in the same folder, preserving the portable profile and user data. |
| Windows MSI | Run the MSI upgrade automatically without repeating the setup wizard. Keep the installation scope, folder, plugin selection and both shortcut preferences. Windows may request elevation for an all-users installation. |

**Verification.** For each package type, install 0.5.0 manually over the previous release, then use **Update** to install a newer test build. After restart, check the version, profile and plugin selection.

- Repeat the in-app update from fresh 0.5.0 MSI installations for **Just for me** and **For all users**. Choose a custom folder and a subset of plugins. Check that the scope, folder, plugin selection and both shortcut preferences stay the same.
- Try a package with a missing signature and one with an invalid signature. In both cases the updater must stop before replacing files and the installed version must still start.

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
