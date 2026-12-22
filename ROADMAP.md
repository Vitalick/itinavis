English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

| Series | Focus | Releases |
| --- | --- | --- |
| 0.4.x | Input, system integration and file tools | [0.4.5](#045---system-integration) **CHECKING** · [0.4.6](#046---confirmation-and-terminal-settings) **CHECKING** · [0.4.7](#047---editor-and-disk-usage-improvements) |
| 0.5.x | Workspace, connections and installation | [0.5.0](#050---workspace-layout) · [0.5.1](#051---server-management) · [0.5.2](#052---terminal-controls) · [0.5.3](#053---documentation-and-screenshots) · [0.5.4](#054---application-installation) |
| 0.6.x | Distribution, updates and refactoring | [0.6.0](#060---in-app-updates) · [0.6.1](#061---update-channels) · [0.6.2](#062---project-refactoring) |
| 0.7.x | AI agents and plugins | [0.7.0](#070---ai-agent-integration) · [0.7.1](#071---mcp-tools-for-file-operations) · [0.7.2](#072---mcp-tools-for-terminals) |

[Possible issues](#possible-issues) · [Plans without a target version](#plans-without-a-target-version)

## 0.4.5 - System integration

**CHECKING**

### System context menus for local files and folders

**CHECKING**

**Windows.** With **System menu** enabled, open the full classic File Explorer menu for the selection on the first right-click. Include available shell extensions without a five-command popup or a separate File Explorer window. File, folder and background menus should follow the current light or dark Itinavis theme.

**macOS.** Keep the Itinavis menu by default. **Open System Menu** opens a native macOS menu at the pointer in Itinavis. **Mouse and keys** can make it the default for local files, folders and drives in any pane layout. Opening the menu must leave Finder closed and require no Accessibility or Automation permission. Support the selected items, Open With, Quick Look, Get Info and sharing. Finder-only extensions may be unavailable.

- [x] Windows 11 - in 0.4.5, opening and dismissing the full menu for a test file, a folder and two files showed 27, 33 and 26 entries respectively. Copy was available in all three menus. Windows Shell copied both selected files and the test verified their contents.
- [x] Windows 11 - in 0.4.5, switching from dark to light and back in one window changed the measured Shell menu background from `#2C2C2C` to `#F9F9F9` and back for a file, folder, mixed selection and pane background.
- [x] Windows 11 - use **Copy** in the actual menu and **Ctrl+V** in another folder. The test used the same Shell objects without replacing the user’s clipboard.
- [x] macOS 26.3.1 - in 0.4.5 (`b171d29`) with **System menu** enabled, the first right-click opened the fallback menu. **Show in Finder** selected the correct file and folder. **Copy** on two marked files and **⌘V** in another folder preserved both names (including a space, `#` and `%`) and all bytes.
- [x] macOS 26.3.1 - the English **Finder** layout and Russian **File Explorer** layout defaulted to the Itinavis menu. **Properties** showed item details in Itinavis. The two marked files stayed marked and changing the menu preserved the layout.
- [x] macOS 26.3.1 - in 0.4.5, **Open System Menu** in the English Finder layout and **macOS menu** in the Russian File Explorer layout worked on a file, folder and two marked files. No Finder window or access prompt appeared. **Esc** preserved both marks. **Duplicate** copied `Тест #50%.txt` byte for byte and **Rename** accepted `Renamed #50%.txt`.
- [x] macOS 26.3.1 - in 0.4.5, **Quick Look** showed the disk image without the diagnostic toolbar or `[DEBUG]`. **Right Arrow** switched between two marked text files and **Esc** preserved both marks. **Share** opened the system picker on the first attempt for each of the three files.
- [ ] macOS - minimize and restore the window, then open **Share** near opposite edges. Check that the picker stays beside the original click and **Esc** dismisses it without sending anything. After restoring the test window, the automation tool could not target the window edges.
- [ ] macOS - check **Open With** and **Get Info** with and without Finder automation access. Paste two files copied from the macOS menu into another folder. Verify names containing spaces, `#` and `%` and compare the contents.

### System context menus for drives

**CHECKING**

Open the system menu with a right-click or a two-finger click on a drive tile, the current drive selector, a drive in **Choose drive**, the sidebar or **This computer**. Target the drive under the pointer and keep the current folder open. In **This computer**, **Shift+F10** opens the selected drive's menu. The gear still edits the name and icon in Itinavis.

In **Places** and **File Explorer**, keep the drive icon and arrow together on a separate button to the left of the path. When you right-click or two-finger click a drive in **Choose drive**, the list stays visible behind its context menu after you release the button. **Esc** returns to the list. A second **Esc** closes it. Choosing a command closes both menus. On Windows, **This computer** and **Recycle Bin** have their own Shell menus.

Show the full set of commands available for that drive in its current state.

| System | Menu to open |
| --- | --- |
| Windows | The File Explorer drive menu, including **Eject** when available. Use the current Itinavis theme. |
| macOS | Use the Itinavis drive menu with a new tab, volume properties, ejection and **Open System Menu** by default. In **macOS menu** mode, show the native drive menu directly at the pointer. Both paths keep Itinavis in front. |
| Linux | The drive menu from the active desktop environment’s file manager, including the available actions to unmount, eject or safely remove the drive. |

**Verification.** With a folder open on one drive, try the other drive's tile, list entry and sidebar entry. Check the current drive selector and the rows in **This computer** separately.

- [x] Windows 11 - in 0.4.5, seven simulated right-clicks opened native menus that stayed visible until dismissed. The tile, list, sidebar and **This computer** each showed 20 entries for `C:\`. **This computer** had 16 entries and **Recycle Bin** had 8 in both views. Cancelling preserved the list and the folder on `D:\`. GPUI also checked the closed selector and the keyboard action.
- [x] Windows 11 - in 0.4.5, the drive, **This computer** and **Recycle Bin** menus followed the switch from dark to light and back without restarting.
- [x] Windows - no removable media were ready during the test. Connect an external drive. Compare both drive menus with File Explorer, choose **Eject** on the external drive and check that only that drive disappears and the folder stays open.
- [x] Windows - in **File Explorer** and **Places**, open **Choose drive** from the button beside the path. Right-click a drive and press **Esc**. Check that the list stays open and the arrow keys move the selection.
- [x] macOS 26.3.1 - in 0.4.5 (`b171d29`), **Open in Finder** targeted the correct volume after a right-click on the current drive selector, tile, drive list entry, sidebar entry and **This computer** row. **Shift+F10** worked in the overview. **Eject** in the sidebar menu removed the 0.4.5 image without changing the open folder.
- [x] macOS 26.3.1 - in 0.4.5 (`0722fbe`), the fallback menus for an SD card in **Choose drive** and in the **Places** sidebar accepted **Eject** after the right button was released. The card stayed listed while busy. After it was freed, only the card disappeared. The mounted image and open folder stayed in place.
- [x] macOS 26.3.1 - in 0.4.5, the drive button sat beside the path in dark **Places** and light **File Explorer**. After a simulated right-click on the mounted DMG, **Choose drive** stayed open behind the fallback menu. **Esc** returned to the list, the up arrow moved the selection and a second **Esc** closed the list. **Open in Finder** closed both menus and opened the DMG without changing the folder in Itinavis.
- [x] macOS 26.3.1 - in 0.4.5 the Itinavis menu stayed over **Choose drive** until dismissed with **Esc**. The test image opened in a new tab. **Properties** showed its mount point, device and capacity. The named **Eject** command removed only that image.
- [x] macOS 26.3.1 - in 0.4.5 a simulated right-click under **Choose drive** kept the list open under the macOS menu. No Finder window or access prompt appeared. The first **Esc** returned to the list and the second closed it. **Eject** removed only the test image, leaving the original folder open.
- [ ] macOS - repeat with a physical two-finger click on a trackpad. The list must stay visible under the macOS menu until a command is chosen.
- [x] Linux - in a container with GIO 2.74.6, the 0.4.5 test confirmed that the system root and a directory inside an enclosing mount do not offer device removal.
- [x] Linux - in 0.4.5 on X11 in Docker, the context menu appeared above **Choose drive** after the right mouse button was released. In **Places** and **File Explorer**, **Esc** returned focus to the list, arrow keys changed the selection and a second **Esc** closed the list. **Copy path** closed both menus and copied `/media/ItinavisTest`. Debian 13 with Mesa 25.0.7 rendered the window by default. In Xvfb on Debian 12 with Mesa 22.3.6 the default renderer showed a blank window, so the test used software OpenGL with `VK_ICD_FILENAMES=/dev/null`.
- [x] Linux - in 0.4.5 on Debian 12, tested the tile, current drive button, sidebar, list, **This computer** and **Shift+F10**. Thunar 4.18.4 opened the right volume and its properties. Both menus offered **Unmount** for the test volume. After a permission error the volume stayed listed. The list excluded individual files mounted by Docker and kept directory mounts.
- [x] Linux - in 0.4.5, GIO 2.74.6 and a simulated USB drive on a private D-Bus session received **Eject** for the selected drive without force. A busy response kept the drive visible. A successful retry cleared the error and preserved the folder.
- [ ] Linux - connect a physical removable drive to a desktop session. Compare device actions with the file manager, eject the drive and check that only its mount disappears. In Docker (`1071865`), GIO listed only the test mount with `can_eject=0`. No physical drive was available. Itinavis uses GIO and FileManager1 and does not import file manager extensions.

### Eject button for drives and disk images on macOS

**DONE**

In the **Finder** and **Places** layouts, show an **Eject** button to the right of each external drive or mounted disk image in the **Locations** section of the sidebar when macOS allows ejection. The button runs the same command as the drive menu without opening the volume.

**Verification.** On a Mac, connect an external drive and mount a DMG. Use the button to eject the image. Only the image volume should disappear from the list. If macOS refuses to eject a busy external drive, show the reason and keep the drive listed.

- [x] Windows - the 0.4.5 GPUI test with simulated volumes checked the button position in both layouts, its absence on a fixed disk and the unchanged folder on failure. Rust checked the Foundation and AppKit call signatures for Apple silicon.
- [x] macOS 26.3.1 - in 0.4.5 (`b171d29`), **Finder** and **Places** showed **Eject** beside both images and no button on the startup disk. The button ejected the 0.4.3 image in **Finder** and the test image in **Places** after its file was closed. Each time only the chosen volume disappeared and the folder stayed open.
- [x] macOS 26.3.1 - in 0.4.5, an open file on a test image blocked ejection from the **Finder** sidebar button in Russian and the **Places** drive menu in English. Both messages explained that the drive was in use and advised closing its files. After closing the file and retrying, the warning and only that volume disappeared. The open folder stayed the same.
- [x] macOS 26.3.1 - in 0.4.5 (`0722fbe`), keeping the root directory of an exFAT SD card open for reading blocked the sidebar button in both **Finder** and **Places**. The Russian and English warnings explained how to retry. After the directory was closed, **Eject** in the **Places** menu removed the card and cleared the warning without changing the open folder or ejecting the DMG.

### Trash in the drive list

**DONE**

Open the current user's **Trash** (**Recycle Bin** on Windows) from the local pane's **Choose drive** list or the row below the drives in **This computer**. The system file manager shows the contents and the pane keeps its current folder or drive overview.

- [x] Windows - in 0.4.5, the English and Russian menus showed **Recycle Bin** and **Корзина**. Clicking the entry opened the Recycle Bin in File Explorer and kept the folder open. GPUI tests also covered keyboard selection, an empty drive list and the absence of the entry over SFTP.
- [x] Windows 11 - in 0.4.5, **This computer** showed the bin in English and Russian. GPUI tests with zero and two drives verified that double-click and **Enter** request the system bin and preserve the overview.
- [x] macOS 26.3.1 - in the 0.4.5 app bundle (`b171d29`), **Choose drive > Trash** kept the folder open. Double-clicking **Trash** or pressing **Enter** in **This computer** preserved the overview. The English and Russian interfaces opened Finder’s Trash. All 14 item paths matched Trash opened from the Dock.
- [x] Linux - in 0.4.5 in Docker (Debian 12, X11, Thunar 4.18.4), choosing **Trash** with the keyboard after **Alt+D** kept the folder open. **Enter** and double-click in **This computer** preserved the overview. All three opened Thunar with the same two names, including Cyrillic, spaces, `#` and `%`, as `gio list trash:///`.

### Applications shortcut in the macOS DMG

**CHECKING**

Use one DMG for all macOS languages. Keep the Itinavis icon and the arrow pointing to the **Applications** shortcut. The shortcut should show the system Applications folder icon, open `/Applications` and accept the app when dragged onto it. Leave room for both labels when Finder shows the path and status bars.

**Verification.** Remount the same image in light and dark mode with Finder’s path and status bars enabled. Check both icons, the arrow and both labels without resizing the window. Open the shortcut and drag Itinavis onto it. Check the installed app in `/Applications`.

- [x] macOS 26.3.1 (Apple silicon) - built the 0.4.5 DMG and verified its checksum, strict app signature, 18 plug-ins, Finder layout and **Applications** alias to `/Applications`. All 22 packaging tests passed.
- [x] macOS 26.3.1 - remounted the same 0.4.5 DMG in light and dark mode. With Finder’s path and status bars visible, both icons, the arrow and both labels fit the original window. Foundation reported **Applications** in English, Russian and Japanese.
- [x] macOS 26.3.1 - the alias opened `/Applications`. In both themes, dragging Itinavis onto it prompted Finder to replace the installed copy. On a test image with the same app and an alias to a temporary folder, the copy matched the original, passed strict signature verification and loaded 18 plug-ins.
- [ ] macOS - on a Mac without Itinavis, drag the app onto **Applications** and check that `/Applications/Itinavis.app` contains 0.4.5. Copying was stopped at the replacement prompt to preserve 0.4.2.

### One system drag preview for files on macOS

**CHECKING**

Dragging files currently shows an Itinavis caption until the pointer leaves the window. macOS then shows its own preview. Moving back into Itinavis can leave both visible.

Follow the Windows behavior. Show the native macOS file icons from the start of the drag, with the system count badge for multiple items. Keep a single preview inside the window, outside it and on return. Preserve the existing drop targets and file operations. Let macOS and the destination handle modifier keys, including Option to copy. Never remove originals on cancellation.

**Verification.** On macOS, drag one file and then several marked files over Finder and back to Itinavis without releasing the button. Cross the window boundary several times. Check that the count stays correct, the caption never appears and the preview disappears after a drop or cancellation.

- [x] macOS 26.3.1 - in a 0.4.5 test build, dragging within the pane started one AppKit session for a single file and one for two marked files. The system requested one and two icons respectively. Both files remained in place after cancellation.
- [x] macOS 26.3.1 - 0.4.5 automated tests confirmed that the native handoff clears the GPUI preview before the pointer leaves the pane. Simulated drops skipped the original tab and opened one copy confirmation on another tab or a subfolder.
- [ ] macOS - a simulated gesture did not confirm delivery on release. Use a mouse or trackpad to check the count badge, return from Finder, drops on the original tab, another tab and a subfolder, and drops in Finder with and without **Option**.
- [x] Windows 11 - in 0.4.5 (`1071865`), the drag tests passed, including Windows Shell integration. With one file and then two marked files, the pointer crossed into File Explorer and back twice per drag with the mouse button held down. Windows showed one icon or a stack without a numeric badge. No Itinavis label appeared. **Esc** cleared the icon, preserved the originals and left the destination empty.
- [x] Linux - in 0.4.5 (`1071865`, Debian 12, X11 in Docker), dragging a file into the other pane opened the copy review. **Esc** left the destination empty. After confirmation the copy matched the source byte for byte. In the automated test, GPUI offered no remote path to the OS even when a local file existed at the same path.

## 0.4.6 - Confirmation and terminal settings

**CHECKING**

### Dim inline suggestions from command history

**CHECKING**

In PowerShell, the suggested suffix from command history blends into the typed text in the light theme and looks even brighter than the input in the dark theme. Honor reduced intensity (`SGR 2`) and its reset (`SGR 22`) when rendering text from any shell. PowerShell suggestions should appear muted gray and remain readable. Preserve colors that shells set explicitly. Once accepted, the text should use normal command highlighting.

**Verification.** In both light and dark themes, run `echo itinavis-history`, then type only `echo itin`. Compare the suggested `avis-history` suffix with another terminal using the same shell settings. Accept the suggestion, then repeat and dismiss it. In both cases, subsequent input should appear at normal intensity.

| Shell | Test setup | Rendering observed in 0.4.5 |
| --- | --- | --- |
| PowerShell on Windows | PSReadLine 2.4.5 with inline history predictions (`History`, `InlineView`) | The terminal receives the dim attribute but drops it when rendering. |
| Bash on Linux | History suggestions via `ble.sh` | The suggestion has distinct text and background colors. |
| Zsh on Linux | History suggestions via `zsh-autosuggestions` | The suggestion appears gray in both themes. |

- [x] Windows and Linux (Debian 12) - tests on patched 0.4.5 verified the PSReadLine 2.4.5 sequence, SGR 2 and 22, contrast in both themes and subsequent input.
- [ ] macOS - accept and dismiss an inline suggestion in both themes.

### Reason a terminal session ended

**CHECKING**

- [x] Windows and Linux - verified exit codes and explanations in the open tab, including SSH.
- [ ] macOS - run exit 0 and exit 7 in separate tabs and interrupt a test SSH connection. Check the last line and the explanation.

An unexpected disconnect can leave the user with only “Shell disconnected”. Keep an explanation of why the session ended in the terminal tab alongside its last output.

- When the shell exits, show the exit code and distinguish a normal exit from an error. If a signal terminated the process, name it when known.
- When a connection drops, show the reported reason, such as a timeout or a disconnect initiated by the server. If the cause is unknown, identify what closed and which details are missing, for example “SSH channel closed. The server provided no reason or exit code.”

**Verification.** Run `exit 0` and `exit 7` in separate local sessions. The first should indicate a normal exit and the second an error with code `7`. In a test SSH session, compare a shell exit with a connection loss that provides no exit status. After the disconnect, keep the last output visible and show the available details about the connection loss.

### Confirmations for closing a tab, closing a window and quitting

**CHECKING**

- [x] Windows and Linux - GPUI verified independent prompts, cancellation, persistence, unsaved edits and pending transfers.
- [ ] macOS - with two SSH windows and window confirmation off, press ⌘Q, tick the checkbox and cancel. Expect a single prompt on retry.

Itinavis currently asks for confirmation each time users click × on a terminal tab or close a window with active sessions. In **Settings > Tabs and shortcuts**, let users turn three prompts off and back on independently. Keep all three enabled by default.

| Setting | When it applies |
| --- | --- |
| **Confirm closing a tab** | Closing one tab. Keep the separate confirmation for closing several tabs together. |
| **Confirm closing a window** | Closing one window while other Itinavis windows remain open. |
| **Confirm quitting the application** | Closing the last window or choosing **Quit Itinavis**. Ask once when quitting, even with multiple windows open. |

Add a **Don't ask again** checkbox to each of the three dialogs. If the user ticks it and confirms the action, disable only that prompt. Keep the choice across restarts. Cancelling leaves the setting unchanged.

Preserve the protections for pinned tabs and locked terminals. Even with window or quit confirmation disabled, warn separately before discarding unsaved edits or cancelling unfinished transfers.

**Verification.** On macOS, open two windows with active SSH sessions. Disable window close confirmation and press `⌘Q`. The quit prompt should appear once. Tick the checkbox and cancel. Both windows should remain open and pressing `⌘Q` again should bring back the prompt.

### Focus the close confirmation in an inactive window

**CHECKING**

- [x] Windows and Linux - in GPUI the inactive window received focus on close and Esc restored focus.
- [ ] macOS - click the red button on an inactive window and immediately press Esc. Repeat with two windows.

Clicking the red close button in an inactive macOS window can show the confirmation while another app still has keyboard focus. When a user clicks the window's close button and confirmation is required, activate that Itinavis window and focus the dialog immediately. Keep the existing confirmation settings and return focus to the previous control on cancellation.

**Verification.** On macOS, leave a session open, switch to another application and click the red close button without first activating Itinavis. Press `Esc` immediately. The dialog should close and the session should remain open. Repeat with two Itinavis windows and check that only the targeted window receives focus. Check the equivalent title bar action on Windows and Linux.

### Confirming permanent deletion with the keyboard

**CHECKING**

- [x] Windows and Linux - tests on patched 0.4.5 with loopback OpenSSH verified Tab, Space, Esc, Enter, persistence and restoring the SFTP prompt.
- [ ] macOS - repeat the SFTP scenario above with an application restart.

After pressing `F8` or `Delete`, users currently have to tick a checkbox to confirm permanent deletion. Remove that requirement.

- Show the dialog by default and list the affected files and folders. Make the **Confirm** button and the warning that deletion cannot be undone prominent. Once the list is ready, focus **Confirm** so a single press of `Enter` confirms deletion. `Esc` cancels.
- Add an optional **Don't ask again for permanent deletion** checkbox, initially unchecked. Let users reach it with `Tab` and toggle it with `Space`. Save the choice only when they confirm.
- Add **Confirm permanent deletion** to **Settings > Transfers and deletion**. Selecting **Don't ask again** turns this setting off. Users can turn it off or back on in settings. Save the choice across restarts.
- When confirmation is off, skip the dialog for permanent deletion. Keep the current choice of deletion method and the preflight checks. If moving items to the trash fails, stop the operation.

**Verification.** On an SFTP server without trash support, select a disposable test file, press `F8`, tick the checkbox and press `Esc`. The file should remain and the next attempt should still prompt. Tick the checkbox again and confirm with `Enter`. After restarting Itinavis, press `F8` on another test file. It should be deleted without a prompt. Turn confirmation back on in settings and check that the prompt returns.

### Default terminal font size

**CHECKING**

- [x] Windows and Linux - verified font size, persistence and setting precedence.
- [ ] macOS - compare new and open terminals while changing application, server list and profile sizes.

On macOS, large terminal text can leave too few rows and columns visible. **Settings > Terminal** lets users choose a font, but the size control is only available in SSH settings.

- Add **Font size** next to **Terminal font**. Let users choose a size from 8 to 96 pixels, preview sample text and restore the default. Save the choice across restarts.
- Apply the size to open and new local and SSH terminals without reconnecting. An explicit size in an SSH profile takes precedence over the server list defaults, which take precedence over the application setting. Show which setting determines the size when an override applies.

### Quick font size changes in a terminal tab

**CHECKING**

- [x] Windows and Linux - verified shortcuts, grid size and reset.
- [ ] macOS - check active tab zoom, trackpad, reset and ⌘0 tab selection.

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

## 0.6.2 - Project refactoring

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
