English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

## 0.4.1 fixes

- Send commands to selected terminals without a confirmation dialog. Direct input shows recent keystrokes and highlights the field while it has focus. Click a terminal to edit just that session, then click the field to resume.
- Tabs fit their titles, shrink with an ellipsis and scroll when space runs out. The scrollbar overlays the tab strip and follows the pane width as you drag the divider.
- Select tabs with Ctrl (⌘ on Mac) or Shift. Dragging shows their new positions and keeps them selected after the move. Right-click to group, move, pin or reconnect them. The close button, middle click and context menu close the selection with one confirmation. A plain click on a tab clears the selection. The × beside the count clears it without switching tabs.
- Double-click a selected server to open the selection in folder order. Clicking outside the selection clears it.
- Full-screen terminal programs such as btop position the cursor correctly. Graphs and text stay aligned to the terminal grid even when the system uses a different font for some symbols.
- The Windows installer checks for a running copy and offers a destination folder, plugins, an optional desktop shortcut and launch after setup. It always creates the Start menu shortcut.
- The macOS disk image places Itinavis on the left and Applications on the right, with an arrow between them.

## 0.4.0

### Launch applications and browse packages and archives

In a file pane, **Ctrl+Enter** on Windows and Linux or **⌘Enter** on macOS will perform the same action as **Open** in the right-click menu.

| Selected item | Enter | Double-click | Open or keyboard shortcut |
| --- | --- | --- | --- |
| Executable file, including Windows `.exe` files and executables without an extension on Linux and macOS | Run the program | Run the program | Run the program |
| macOS `.app` bundle or Linux AppImage | Browse the contents in Itinavis without launching the app | Launch the app | Launch the app |
| Supported archive | Browse the archive in Itinavis | Browse the archive in Itinavis | Open in the system’s default application for this archive type |

### Disk usage analysis

Under **Settings > Plugin settings**, the `analysis` plugin will offer a **Thread count** setting. It will control how many threads scan folders in parallel to calculate disk usage.

During a scan, the dedicated disk usage tab will sort results by **Space used** as sizes update, with the largest items first.

While the pointer is over a result row, the rows will stay in place. The scan will continue and sizes will keep updating. A yellow pause icon and **Sorting paused** will appear above the table.

As soon as the pointer leaves the result rows, the table will sort by the latest values and the pause indicator will disappear. Hovering over the header or empty space will keep live sorting active.

Hovering over a size map tile will show the size in a readable unit alongside the exact byte count, for example **1.5 GiB (1,610,612,736 bytes)**. Digit grouping and the decimal separator will follow the interface language. The tooltip will also keep the path and percentage shares.

### Terminal font

On macOS, Windows and Linux, the terminal will use the system’s default monospaced font so that characters and columns line up.

Under **Settings > Terminal**, choose an installed monospaced font for local and SSH terminals or restore the system default. A font set in an SSH profile will take precedence for that connection.

If a font specified in imported settings or an SSH profile is missing on the destination computer, Itinavis will automatically select that system’s default monospaced font.

### File and folder context menus

On Windows, Linux and macOS, **Settings > File panes > Mouse and keys** will let you choose **System menu** or **Itinavis menu** for local files and folders. Remote folders will keep the Itinavis menu.

Windows will load menu handlers in the background. The compact menu will offer common commands and **Show more options** for the full Shell menu. macOS will use a native menu with Finder actions. On Linux, desktop file manager actions will appear above the Itinavis commands.

### Terminal alerts and new output

Local and SSH terminals will play the system sound when the shell or running program sends a bell. A keystroke alone will never trigger a sound.

- Under **Settings > Terminal**, test or disable the sound. Mute individual tabs from the terminal context menu.
- Restart the sound immediately when the terminal rings again. A bell alone will leave the terminal and tab appearance unchanged.
- When you scroll up to read earlier lines, keep your place as output arrives. Show a **New output ↓** button to jump to the latest line and resume automatic scrolling.

### Add keys to the macOS SSH agent

Itinavis 0.3.1 can use keys already loaded in the macOS `ssh-agent`. In 0.4.0, you’ll be able to add a key to the agent from Itinavis.

For example, the first time you connect over SFTP, you’ll enter the key’s passphrase and choose whether to add the key. While it’s loaded, other clients using the same agent, including `ssh` in Terminal and Git over SSH, can use it without asking for the passphrase again.

We’ll evaluate adding keys to Windows agents separately.

### Customize file icons

The new **Icons** section in file pane settings will let you choose how much detail to show and where to load icons from.

- Keep system icons by default, show only file type icons, use a standard set or hide icons. Selected items will stay clearly marked in every mode.
- Choose separately for local, network and removable drives whether to read individual icons from programs and shortcuts. SFTP and cloud panes will use file type icons without downloading the files.
- Preview icon sizes for lists and tiles at the current display scale. Choose which markers to show for shortcuts, hidden files and system files.
- Assign custom icons to folders and groups of extensions, set rule priority and restore system defaults. Cached icons will refresh when system associations or the OS theme change.

## Plans without a target version

### Master password for settings

Add an optional master password to protect application settings and encrypt exported files, including server profiles and plugin preferences. Importing a protected file will require the password. Existing JSON files will still open without one.

### RAW photo previews and other image formats

- Start with embedded previews for RAW photos in ARW, CR2, CR3, NEF, DNG, RAF, ORF, RW2 and PEF files. When a preview is available, the viewer will show it without processing the full RAW image.
- Add support for HEIF and HEIC photos, AVIF and JPEG XL (JXL). The viewer already supports still WebP images, JPEG, PNG, GIF, BMP and TIFF.

### Video and animated images

The viewer currently shows the first frame of an animated image. Videos and animated images will play automatically when you open a preview or select another file with the preview pane open.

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

Itinavis already starts [local, reverse and SOCKS5 forwarding](docs/USER_GUIDE.md#port-forwarding) when you connect using an SSH profile with enabled rules.

- Connect through multiple SSH jump hosts and manage active tunnels. Open an SFTP command tab even when the server does not provide a shell.
- Add parameters and prompts to saved commands, and let scripts work with windows, tabs and session events.
- Open remote desktops in RDP tabs on Windows.

### Viewers, settings and updates

- Extend PDF viewing to macOS and Linux and add table previews for Parquet, ORC and Avro.
- Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.
- Offer signed builds and a choice between stable and preview updates.
