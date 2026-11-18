English | [Русский](README.ru.md)

# Itinavis

Itinavis is a concept for a desktop workspace that brings file management, terminal sessions, and disk usage analysis together. Browse local folders, servers, and cloud storage in one window, then act on the current location or selection.

- **File workspace.** Use a familiar single-pane file browser or arrange independent panes side by side. Each pane has its own location, view, and controls.
- **Connections and terminal.** Browse remote files over SFTP or FTP and access S3-compatible storage. Open an SSH shell in the folder you are viewing when the server allows it.
- **Search and disk usage.** Find files, calculate a folder's size in the file list, or analyze selected folders or a disk in the background. Follow progress and results in the same workspace.
- **Extensibility.** The workspace is designed to accept new features, storage connectors, and analyzers as separate Rust crates through small, shared interfaces. Installable plugins are a future possibility.

For example, you could open a server folder beside a local folder, inspect the server folder in a terminal, transfer files, and check how much space the local copy takes.

The project is at the concept stage. Local design notes and other private materials belong in the Git-ignored `private/` directory.
