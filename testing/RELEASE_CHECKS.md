English | [Русский](RELEASE_CHECKS.ru.md)

# Itinavis 0.4.5 and 0.4.6 checks

Use the **0.4.6** build for both sets of changes. Use disposable files and a dedicated SSH/SFTP server for deletion, drag and disconnection tests. Record the OS version, commit and result in both copies of this list.

## Prepare the Mac

Install the [build tools](../docs/BUILD.md#macos). Run these commands from the repository root using the architecture that will run the app.

```sh
uv run packaging/build.py plugins
cargo test --locked --workspace --all-features
uv run packaging/test_packages.py -v
cargo run --locked -p itinavis-ui
```

- [ ] macOS - check that the tests pass. In **Settings > Plugins**, verify that 18 external modules load, including SSH and SFTP.

## macOS - system integration from 0.4.5

- [ ] Minimize and restore the window. Choose **Share** from the macOS menu near opposite edges. The picker opens beside the click and **Esc** dismisses it without sending anything.
- [ ] Check **Open With** and **Get Info** with and without Finder automation permission. Use the macOS menu to copy two files with spaces, `#` and `%` in their names. Paste with **⌘V** into another folder and compare names and contents.
- [ ] In **Choose drive**, use a two-finger click on a volume. The list stays visible behind the macOS menu until a command is chosen. The first **Esc** returns focus to the list and the second closes it. Ejecting a test image removes only its volume and keeps the open folder.
- [ ] Drag one file and then several from Itinavis to Finder and back. Only the system icons and the correct count for multiple files appear. Dropping on the original tab should skip copying. Another tab or a subfolder should prompt once. Repeat in Finder with and without **Option**. After **Esc**, the icons disappear and the originals remain.
- [ ] [Build](../docs/BUILD.md#release-build-and-launch) the release app and plugins, then run `uv run packaging/build.py package`. On a Mac without Itinavis, open the DMG and drag the app to **Applications**. Verify that `/Applications/Itinavis.app` is version 0.4.6, launches and loads the plugins. Check its signature with `codesign --verify --deep --strict /Applications/Itinavis.app`.

## macOS - terminal and confirmations from 0.4.6

- [ ] In a shell with history suggestions, run `echo itinavis-history` and type `echo itin`. The suffix is readable and dim in both themes. Accept it, type the prefix again and dismiss it. Subsequent input has normal brightness.
- [ ] Run `echo final-output` in two local tabs, then `exit 0` in one and `exit 7` in the other. Check the last line, normal exit and error with code 7. Compare a known signal, a normal SSH exit and an interrupted connection. Check the reason or an explanation of what is unknown.
- [ ] With two SSH windows, turn off only **Confirm closing a window** in **Settings > Tabs and shortcuts**. Press **⌘Q**, tick **Don't ask again** and cancel. Both windows stay open. Pressing **⌘Q** again shows a single prompt.
- [ ] Test each of the three [confirmations](../docs/USER_GUIDE.md#close-confirmations) independently. Only a confirmed choice persists across restarts. Check the separate prompt for multiple tabs and protections for pinned tabs, locked terminals, edits and unfinished transfers.
- [ ] Enable the prompts, switch to another application, click the inactive Itinavis window's red close button and press **Esc** immediately. The dialog takes focus and closes, then the previous control accepts input. Repeat with two Itinavis windows.
- [ ] Select a disposable SFTP file without a recycle bin and press **F8**, **Tab**, **Space** and **Esc**. The file remains and the next attempt prompts again. Tick the box again and confirm with **Enter**. After a restart a second disposable file is deleted without a prompt. Enable **Settings > Transfers and deletion > Confirm permanent deletion** and verify that the prompt returns. The local recycle option remains available and a recycle failure stops the operation.
- [ ] In **Settings > Terminal**, check the preview, the 8 and 96 pixel limits, restore to 14 and persistence across restarts. Compare existing and new tabs. An SSH profile overrides server list defaults, which override the app setting. Check the source in the menu and verify that the connection stays open.
- [ ] In SSH with a profile size, test **⌘+**, **⌘=**, **⌘-** and **⌘** with trackpad scrolling. Only the active tab changes. Check the grid with `stty size`, the cursor and the selection. Shortcuts should neither type into the shell nor scroll history. **⇧⌘0** restores the profile size and **⌘0** selects a tab.

## Windows and Linux

- [x] 0.4.6 - `cargo test --locked --workspace --all-features` passed 963 tests on Windows and 935 on Linux. The default runs excluded 55 and 38 tests respectively. Separate runs covered the scenarios below, both SDK examples and packaging. On each system 21 packaging tests passed and one required Foundation and AppKit.
- [x] Windows 11 - all 20 external plugins were ready. Verified Windows Shell menus, theme switching, copying, dragging and PSReadLine 2.4.5 suggestions via ConPTY. With two CMD windows, `WM_CLOSE` activated the requested window and its dialog. **Esc** kept both sessions open.
- [x] Linux - all 18 external plugins were ready. On Debian 12 under X11 in Docker, checked inactive window focus, grid size, Bash suggestions with `ble.sh` and Zsh suggestions with `zsh-autosuggestions`. The 0.4.5 checks covered Thunar menus and trash, file dragging and ejection with a simulated GIO device.
- [x] Windows and Linux - checked independent prompts, font settings, local and network terminals, SSH exit and connection loss, and deletion with and without confirmation on a test SFTP server.
- [ ] Windows 11 - connect a physical removable drive, compare its menu with File Explorer and choose **Eject**. Only the selected drive should disappear and the original folder on another drive should stay open. No media was available during testing.
- [ ] Linux - in a graphical session with a physical removable drive, compare actions with the file manager. Only the selected volume should disappear after ejection. The test mount in the container had `can_eject=0`.
