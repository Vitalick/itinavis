English | [Русский](PLUGINS.ru.md)

# Itinavis plugins

The core package runs with an empty `plugins/` directory. Put trusted modules in `plugins/` beside the executable, or in `Itinavis.app/Contents/MacOS/plugins/` on macOS. Close the application before replacing a library. Restart after changing the directory or the enabled list.

## Choose a set

- **Settings > Plugins** shows each module, its state, required dependencies, optional integrations and any blockers. A missing requirement or dependency cycle disables the affected modules. A missing optional integration leaves the other operations available. Saving applies to the next start of that workspace.
- Run `itinavis-cli plugins` to print the same registry. `--workspace DIRECTORY` or `--portable` selects the profile. For a single process, `ITINAVIS_DISABLE_PLUGINS=ssh,s3` disables the named modules.
- On Windows, run `.\Install-Itinavis.ps1 -CoreOnly` in the extracted package for a new local installation. With a full archive, `.\Install-Itinavis.ps1 -Plugins sftp,json,outline` installs those modules and SSH. Selecting HTTP also installs WebDAV. Selective updates retain other installed modules. Use Settings to disable them.
- To build a package from source, build the release applications and helpers as described in the README. For the full set, run `./packaging/Build-Plugins.ps1 -Release` and then `./packaging/Package.ps1`. Run `./packaging/Package.ps1 -CoreOnly` to omit the optional binaries.

Both packages ship the same UI and CLI executables. Local files, local shells, text and hex previews, syntax highlighting, search, editing, transfers, serial ports, TCP, Telnet and the rclone adapter are built in. The adapter needs a separate rclone executable. You can still disable built-in tools under **Settings > Plugins**. The local file and terminal surfaces always remain available there.

| Module ID | Installed library name without the extension | Purpose |
| --- | --- | --- |
| `ssh` | `terminal-ssh` | SSH sessions and commands |
| `sftp` | `filesystem-sftp` | Remote files over SSH. Requires `ssh`. |
| `s3`, `ftp`, `webdav` | `filesystem-s3`, `filesystem-ftp`, `filesystem-webdav` | Object storage, FTP/FTPS and WebDAV |
| `http` | `filesystem-http` | HTTP and HTTPS files. Requires `webdav`. |
| `sql`, `import` | `interface-sql`, `interface-import` | SQLite queries and XML session import |
| `analysis` | `multi-analysis` | Disk usage data and map layout |
| `json`, `toml`, `yaml`, `markdown` | `lister-json`, `lister-toml`, `lister-yaml`, `lister-markdown` | Independent formatted document previews |
| `image`, `pdf` | `lister-image`, `lister-pdf` | Still images and PDF pages. PDF is available on Windows. |

Each lister depends on the built-in `viewer`. With a formatter disabled, F3 and Ctrl+Q keep the source view and syntax highlighting. With a media plugin missing, the viewer can still show the file prefix as text or hex. The optional `itinavis-outline` and `itinavis-table` programs use explicit F3 associations. See the [viewer SDK](sdk/itinavis-viewer-sdk/README.md) to associate custom extensions with existing languages or supply your own syntax tokens.

**Network > Import servers from XML** opens a preview. Each skipped profile names its unavailable provider. A combined session can use its remaining channel. Review the selected rows and apply the changes explicitly. Opening the preview never connects to a server.

## Add an executable provider

Place a directory named after the plugin ID under `plugins/`. Include a UTF-8 `plugin.json` and an executable with the specified basename. On Windows the host supplies `.exe` when omitted. On Unix set the executable bit. Only install programs you trust. Plugins run with the permissions of the current user. The host reads executable manifests at startup. Native libraries run inside the application.

```json
{
  "api": 1,
  "id": "file-info",
  "kind": "interface",
  "title": "File information",
  "program": "file-info",
  "requires": ["files"],
  "optional": []
}
```

Build the sample with `cargo build -p itinavis-plugin-sdk --example file-info`. Copy the program from `target/debug/examples/` and the manifest from `sdk/itinavis-plugin-sdk/examples/` to `plugins/file-info/`. Restart and open **Tools > File information**. The Rust helper `itinavis_plugin_sdk::run` handles one request and returns bytes. Any language can implement the protocol.

IDs use lowercase ASCII letters, digits and hyphens, up to 64 characters. They must be unique. The program must be in the plugin directory. Use `extensions` for file extensions without dots. The registry rejects invalid manifests, unknown API versions, absent executables and attempts to override reserved IDs.

| Kind | Invocation and result |
| --- | --- |
| `interface` | A Tools command receives `{"op":"menu","path":null}` or the current local file path. Returns UTF-8 text. |
| `content` | An explicit file inspector receives `{"op":"content","path":"..."}`. Returns UTF-8 text for a dialog. The optional size-map adapter is described below. |
| `archive` | Specify `extensions`, for example `["zip"]`. Opens the selected local archive as a read-only tab. |
| `filesystem` | Opens a read-only virtual root in a file tab. |
| `terminal` | Runs the local program in an interactive PTY. It receives terminal I/O directly. |
| `lister` | Requires `viewer`. Supports text, structured previews and syntax highlighting. F3 honors explicit associations first when external viewers are enabled. See the [viewer guide](README.md). |

The `interface` kind covers extensions to the user interface. API v1 supports menu commands. Themes and other appearance settings are planned for this kind. Existing manifests with `"kind":"menu"` still load and appear as `interface`.

Interface, content, archive and filesystem programs receive the argument `itinavis-plugin-v1`, one JSON request on standard input and EOF. Return bytes on standard output and exit with code 0. Requests are limited to 64 KiB, text replies to 256 KiB and each call to 15 seconds. The host treats response text as data. It does not execute it.

Virtual folders receive `{"op":"list","path":"/"}` and return a JSON array such as `[{"name":"docs","kind":"folder"},{"name":"note.txt","kind":"file","size":3}]`. Names must be unique direct children. A request such as `{"op":"read","path":"/note.txt"}` returns the raw bytes. Archive requests also contain an absolute local `archive` path. Limits are 100,000 rows, 8 MiB per listing, 64 MiB per file and 4,096 UTF-8 bytes per path. See `sdk/examples/zip` and `sdk/examples/virtual-files`. Run `./packaging/Test-PluginSdk.ps1` to build both examples and read their data through the application adapter.

## Folder totals and maps

Space and `itinavis-cli analyze . --depth 0` calculate a summary. Local scans stream directory entries. A first detailed analysis needs another pass if only a total is cached. Completed maps can supply totals and nested views.

To install a map provider, use `"kind":"content","adapter":"size-map"` with the executable basename and install the `analysis` module. The first active provider in ID order handles local maps. `ITINAVIS_SIZE_ANALYZER` overrides that choice. The program must accept `--no-gui --max-depth 0 --scan <folder> --export <report.csv>`, print a summary like `5 files, 3 folders, 1234 logical bytes, 0 scan errors`, and export columns `path`, `kind` and `logical_bytes`. Include the absolute root and all descendants. Kinds are `file` and `directory`. The host removes the temporary report.

## Update a native module

Run `./packaging/Build-Plugins.ps1` before testing. Add `-Release` for release builds or `-Offline` to use cached dependencies. The script installs libraries under the selected Cargo profile in `plugins/`. To replace a single release module, run `./packaging/Build-Plugin.ps1 -Name ssh -Destination ./target/release/plugins`. Restart Itinavis to load the new version.

Each native module registers in `plugins/modules/<id>.rs`. Its type and stable ID are defined in `sdk/native/plugin.rs`. Installed libraries use `<type>-<id>` with `.dll` on Windows, `.dylib` on macOS or `.so` on Linux. A module spanning multiple types uses `multi`. For example, the JSON viewer installs as `lister-json.dll` on Windows. Keep using the ID `json` in settings, dependencies and build commands. The Windows installer migrates managed libraries during an update and preserves customized files.

The registration ABI and module contracts live in `sdk/native/`. The filesystem ABI is defined in `crates/itinavis-fs-sdk/src/lib.rs`. The channel interface in `crates/itinavis-ssh-api/src/channel.rs` lets SFTP use an authenticated SSH connection.

The host checks the module ID, ABI and required operations. Versioned entry points use integers, borrowed bytes, callbacks and opaque handles. Rust objects stay with the component that owns them. For example, the XML reader borrows the input bytes and sends a structured preview back to the host for review. Third-party providers can use the executable SDK without reserving a native slot.
