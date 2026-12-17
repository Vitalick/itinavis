English | [Русский](ROADMAP.ru.md)

# Itinavis roadmap

For features available today, see the [user guide](docs/USER_GUIDE.md).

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
- On Linux and Windows, offer to add a key to the local SSH agent after a successful sign-in with that key, if the agent is running.
- Connect through multiple SSH jump hosts and manage active tunnels. Open an SFTP command tab even when the server does not provide a shell.
- Add parameters and prompts to saved commands, and let scripts work with windows, tabs and session events.
- Open remote desktops in RDP tabs on Windows.

### Viewers, settings and updates

- Extend PDF viewing to macOS and Linux and add table previews for Parquet, ORC and Avro.
- Review changes and sync workspace settings through Git. Keys, local paths, logs and live session data will stay on the device.
- Offer signed builds and a choice between stable and preview updates.
