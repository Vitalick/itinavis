English | [Русский](PLUGINS.ru.md)

# Itinavis plugins

The portable Windows build stores plugins in `app/plugins/`, the installed version in `plugins/` beside the executable and macOS in `Itinavis.app/Contents/MacOS/plugins/`. Linux includes them inside the AppImage. Use a [local build](docs/BUILD.md#local-builds) for a custom set. Load only trusted libraries. Restart after changing modules or the enabled list.

## Choose a set

- **Settings > Plugins** lists built-in modules first, followed by external modules. Each group is sorted by the displayed name. Search for a name, ID, type or dependency. The checkbox controls loading on the next start. The status shows the current session. A missing required dependency blocks the affected module. Optional dependencies add features when available.
- Open **Plugin settings** from a row in the list. Use the dropdown to switch modules. Each page shows the module status and any options it provides, such as image orientation handling or table column width. Apply the changes and reopen the preview. Cancelling leaves the last applied values in place.
- If a provider fails to load, the other modules remain available. A restored tab displays the missing plugin ID. Restore or enable the module and restart to use that tab again.
- Run `itinavis-cli plugins` to print the same registry. `--workspace DIRECTORY` or `--portable` selects the profile. For a single process, `ITINAVIS_DISABLE_PLUGINS=ssh,s3` disables the named modules.
- Releases include all modules for the platform. Choose which ones to enable in settings. SFTP requires SSH. HTTP needs WebDAV and the shared network service. S3 and WebDAV require that service too.

Both packages ship the same UI and CLI executables. Local files, local shells, text and hex previews, syntax highlighting, search, editing, transfers, serial ports, TCP, Telnet and the rclone adapter are built in. The adapter needs a separate rclone executable. You can still disable built-in tools under **Settings > Plugins**. The local file and terminal surfaces always remain available there.

| Module ID | Installed library name without the extension | Purpose |
| --- | --- | --- |
| `ssh` | `terminal-ssh` | SSH sessions and commands |
| `sftp` | `filesystem-sftp` | Remote files over SSH. Requires `ssh`. |
| `network` | `service-network` | Shared HTTP client. No tabs, commands or settings of its own. |
| `s3`, `webdav` | `filesystem-s3`, `filesystem-webdav` | Object storage and WebDAV. Both require `network`. |
| `ftp` | `filesystem-ftp` | FTP and FTPS. Independent of `network`. |
| `http` | `filesystem-http` | HTTP and HTTPS files. Requires `webdav`. |
| `sql`, `import` | `interface-sql`, `interface-import` | SQLite queries and import of INI settings and XML sessions |
| `analysis` | `multi-analysis` | Disk usage data and map layout |
| `json`, `toml`, `yaml`, `markdown` | `viewer-json`, `viewer-toml`, `viewer-yaml`, `viewer-markdown` | Independent formatted document previews |
| `image`, `pdf` | `viewer-image`, `viewer-pdf` | Still images and PDF pages. PDF is available on Windows. |
| `table` | `viewer-table` | Sort and filter CSV, TSV and JSON Lines |
| `web` | `viewer-web` | JavaScript and CSS formatting and adjacent source maps |
| `svg` | `viewer-svg` | Static SVG rendering with an XML source view |
| `compat` | `multi-compat` | WCX, WFX, WLX and WDX on Windows |

Each viewer plugin depends on the built-in `viewer`. With a formatter disabled, F3 and Ctrl+Q keep the source view and syntax highlighting. With a media plugin missing, the viewer can still show the file prefix as text or hex. Markdown outlines and tables run inside the native viewers. The standalone programs under `sdk/examples` demonstrate the executable protocol. See the [viewer SDK](sdk/itinavis-viewer-sdk/README.md) to associate custom extensions with existing languages or supply your own syntax tokens.

The **import** plugin handles both formats. Open **View > Settings > Import settings** (on macOS, **Itinavis > Import settings**) to choose an INI file and its encoding or import server profiles from XML. **File > Network > Import servers from XML** also opens the XML preview. Each skipped profile names its unavailable provider. A combined session can use its remaining channel. Review the selected rows and apply the changes explicitly. Opening the preview never connects to a server.

## Windows modules

Install `multi-compat.dll` with the other plugins. Place a trusted WCX, WFX, WLX or WDX library in `plugins/` or one subfolder below it with its dependencies. Suffixes ending in `64` are recognized too. Keep `itinavis-cli.exe` next to the desktop application. Restart and check the plugin list in Settings. For example, `demo.wcx64` appears as `wcx-demo`. Give different modules of one format distinct filenames. The DLL architecture must match the application. Discovery checks the PE header. Missing DLL dependencies or exports may only surface on first use.

- **WCX**. Select a local archive and run the module from Tools. The archive opens as a read-only folder. Copy files or directories out of it.
- **WFX**. Open the provider root from the same menu to browse and read files. Password prompts, interactive provider dialogs and writes are unsupported.
- **WLX**. Select a local file and launch the viewer from the menu, or associate extensions with it for F3. It opens a separate window.
- **WDX**. Select a local file to inspect its fields. Use the local columns settings to add fields from a module.

These libraries run in another process with access to the current user's data. Install only trusted modules. WCX, WFX and WDX requests have a 15-second deadline and start with fresh state each time. Password callbacks, multi-volume archives and other advanced operations may be unavailable. Compatibility covers the operations listed above. Registration alone cannot guarantee that every version will work.

## Add an executable provider

Place a directory named after the plugin ID under `plugins/`. Include a UTF-8 `plugin.json` and an executable with the specified basename. On Windows the host supplies `.exe` when omitted. On Unix set the executable bit. Only install programs you trust. Plugins run with the permissions of the current user. The host reads executable manifests at startup. Native libraries run inside the application.

```json
{
  "api": 1,
  "id": "file-info",
  "kind": "interface",
  "name": {
    "en": "File information",
    "ru": "Сведения о файле"
  },
  "description": {
    "en": "Show the path and size of a selected local file.",
    "ru": "Показ пути и размера выбранного локального файла."
  },
  "program": "file-info",
  "requires": [
    "files"
  ],
  "optional": [],
  "settings": [
    {
      "key": "file_name_only",
      "name": {
        "en": "Omit the parent directory",
        "ru": "Скрывать путь к папке"
      },
      "default": false
    }
  ]
}
```

The plugin supplies translations in `name` and `description`, including those of individual settings. Specify a boolean `default` for a checkbox or a string for a text field. For a fixed list, add `choices` with stable `value` strings and localized `name` objects. The host stores values in `plugin-settings.json` per workspace. Use these fields for non-secret preferences only. The executable receives its own settings as a JSON object in `ITINAVIS_PLUGIN_SETTINGS`. Rust programs can call `itinavis_plugin_sdk::settings()`. Legacy manifests using `title` or the former `lister` kind still load.

Build the sample with `cargo build -p itinavis-plugin-sdk --example file-info`. Copy the program from `target/debug/examples/` and the manifest from `sdk/itinavis-plugin-sdk/examples/` to `plugins/file-info/`. Restart and open **File > Tools > File information**. The Rust helper `itinavis_plugin_sdk::run` handles one request and returns bytes. Any language can implement the protocol.

IDs use lowercase ASCII letters, digits and hyphens, up to 64 characters. They must be unique. The program must be in the plugin directory. Use `extensions` for file extensions without dots. The registry rejects invalid manifests, unknown API versions, absent executables and attempts to override reserved IDs.

| Kind | Invocation and result |
| --- | --- |
| `interface` | A Tools command receives `{"op":"menu","path":null}` or the current local file path. Returns UTF-8 text. |
| `content` | An explicit file inspector receives `{"op":"content","path":"..."}`. Returns UTF-8 text for a dialog. The optional size-map adapter is described below. |
| `archive` | Specify `extensions`, for example `["zip"]`. Opens the selected local archive as a read-only folder in the current tab. |
| `filesystem` | Opens a read-only virtual root in a file tab. |
| `terminal` | Runs the local program in an interactive PTY. It receives terminal I/O directly. |
| `viewer` | Requires `viewer`. Supports text, structured previews and syntax highlighting. F3 honors explicit associations first when external viewers are enabled. See the [viewer guide](docs/USER_GUIDE.md#viewers-and-analysis). |

The `interface` kind covers extensions to the user interface. API v1 supports menu commands. Themes and other appearance settings are planned for this kind. Existing manifests with `"kind":"menu"` still load and appear as `interface`.

Interface, content, archive and filesystem programs receive the argument `itinavis-plugin-v1`, one JSON request on standard input and EOF. Return bytes on standard output and exit with code 0. Requests are limited to 64 KiB, text replies to 256 KiB and each call to 15 seconds. The host treats response text as data. It does not execute it.

Virtual folders receive `{"op":"list","path":"/"}` and return a JSON array such as `[{"name":"docs","kind":"folder"},{"name":"note.txt","kind":"file","size":3}]`. Names must be unique direct children. A request such as `{"op":"read","path":"/note.txt"}` returns the raw bytes. Archive requests also contain an absolute local `archive` path. Limits are 100,000 rows, 8 MiB per listing, 64 MiB per file and 4,096 UTF-8 bytes per path. See `sdk/examples/zip` and `sdk/examples/virtual-files`. On Windows, run `./packaging/Test-PluginSdk.ps1` to build both examples and read their data through the application adapter.

## Folder totals and maps

Space and `itinavis-cli analyze . --depth 0` calculate a summary. Local scans stream directory entries. A first detailed analysis needs another pass if only a total is cached. Completed maps can supply totals and nested views.

To install a map provider, use `"kind":"content","adapter":"size-map"` with the executable basename and install the `analysis` module. The first active provider in ID order handles local maps. `ITINAVIS_SIZE_ANALYZER` overrides that choice. The program must accept `--no-gui --max-depth 0 --scan <folder> --export <report.csv>`, print a summary like `5 files, 3 folders, 1234 logical bytes, 0 scan errors`, and export columns `path`, `kind` and `logical_bytes`. Include the absolute root and all descendants. Kinds are `file` and `directory`. The host removes the temporary report.

## Share a service between native plugins

Update the applications and network modules together when switching from an older package. A selective build such as `uv run packaging/build.py plugins --name http` (macOS/Linux) or `./packaging/Build-Plugins.ps1 -Name http` (Windows) stages `network`, `webdav` and `http` in dependency order. Disabling `network` blocks S3, WebDAV and HTTP on the next launch. FTP, FTPS, SSH and SFTP remain independent of it.

The UI and CLI each supply the TLS client for their process through `itinavis-tls-sdk`. The built-in implementation owns Rustls, Ring, certificate validation and TLS sessions. The plugin owns the socket. The HTTP service provides a single runtime, separate connection pools and streaming responses through `itinavis-network-sdk`. The caller controls credentials, request signing and redirects. A network service handles sensitive headers and data, so install only trusted modules. SSH uses its own protocol implementation. Rendering stays in the GUI application.

To expose a shared operation, register a native slot, use the `service` type for a provider with no other role, and export a versioned C entry point returning a table of functions. A provider with other roles can also expose services. See `plugins/network-plugin/register.rs` and `sdk/itinavis-network-sdk/src/abi.rs` in the source tree.

Declare each directly used provider in `requires` or `optional` in the consumer's `register.rs`. Include `itinavis_plugins::export_host_bridge!();` once in each native client. For policy checks and dispatch, use `itinavis_plugins::client` to keep registry discovery in the application. After discovery, use the service SDK. Its bindings call `service_symbol` for direct active dependencies or `builtin_service` for host services. These unsafe calls require the exact C signature. Never pass Rust objects across the boundary. Release handles in the allocating module. Missing optional services return no entry point. Missing required services and dependency cycles block only affected modules. In a standalone Rust host, call `itinavis_network_tls::install()` before using these SDKs. For plain HTTP only, `itinavis_plugins::registry()` also suffices.

## Add a native sidebar section

In `register!`, put `sidebar: include_bytes!("sidebar.json"),` immediately before `requires`. Rebuild the module and restart Itinavis. Each section appears after the built-in buttons. The application handles focus, navigation, pinning and visibility. This optional ABI v1 query is independent of `metadata`. Existing modules can omit it.

The following example uses the import plugin's `menu: [Import, ImportXml, Undo]` registration.

```json
[
  {
    "id": "sources",
    "title": { "en": "Import", "ru": "Импорт" },
    "icon": "import",
    "items": [
      { "id": "servers", "title": { "en": "Servers from XML…", "ru": "Серверы из XML…" }, "menu": "ImportXml" }
    ]
  }
]
```

- Keep the UTF-8 array within 64 KiB. Use stable IDs of 1-64 ASCII letters, digits, dots, underscores or hyphens. Section IDs are unique per plugin and item IDs per section, across all levels. The layout stores pins by plugin and section ID.
- Give each title at least one translation. The host tries the locale, base language, English and then the first available translation. Choose `import`, `folder`, `list`, `database`, `terminal` or `bookmark` for the section icon.
- Give each section a nonempty `items` list. A group has a nonempty `children` list of the same item format, up to eight levels total. A leaf has exactly one of `menu` and `action`. A menu name must be registered by this plugin. Standard command availability checks still apply.
- For a plugin operation such as `"action": "refresh"`, use the same identifier rules and supply a `handler` in `register!`. The host calls it on a worker with `sdk::SIDEBAR_ACTION` and `sdk::symbol("refresh")`. Return `1` for success. Invalid registrations prevent the module from loading.

## Update a native module

On macOS and Linux, run `uv run packaging/build.py plugins` before testing. Use `--release` for release builds, `--offline` to use cached dependencies and `--name ssh` for a single plugin. On Windows, use `./packaging/Build-Plugins.ps1` with `-Release`, `-Offline` or `-Name ssh`. The scripts install libraries in the selected Cargo profile's `plugins/` directory. Restart Itinavis to load the new version.

`crates/` contains the host, CLI, configuration and runtime registry. SDK crates and native contracts live in `sdk/`. Built-in modules keep their metadata with the implementation in `internal_plugins/`. In `plugins/`, related crates share a prefix, for example `ssh`, `ssh-client` and `ssh-plugin`. A native provider includes its `metadata.json` in the library via `register!`. List each supported type in `kinds`. Native code can read its current preferences with `sdk::setting` and `sdk::setting_bool`.

Each native module registers in `plugins/<id>-plugin/register.rs`. Its type and stable ID are defined in `sdk/native/plugin.rs`. Installed libraries use `<type>-<id>` with `.dll` on Windows, `.dylib` on macOS or `.so` on Linux. A module spanning multiple types uses `multi`. For example, the JSON viewer installs as `viewer-json.dll` on Windows. Keep using the ID `json` in settings, dependencies and build commands. The Windows installer migrates managed libraries during an update and preserves customized files.

The registration ABI and module contracts live in `sdk/native/`. The filesystem ABI is defined in `sdk/itinavis-fs-sdk/src/lib.rs`. The channel interface in `sdk/itinavis-ssh-api/src/channel.rs` lets SFTP use an authenticated SSH connection.

The host checks the module ID, ABI and required operations. Versioned entry points use integers, borrowed bytes, callbacks and opaque handles. Rust objects stay with the component that owns them. For example, the XML reader borrows the input bytes and sends a structured preview back to the host for review. Third-party providers can use the executable SDK without reserving a native slot.
