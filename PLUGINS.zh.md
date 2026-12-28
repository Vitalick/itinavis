[English](PLUGINS.md) | [Русский](PLUGINS.ru.md) | 简体中文

# Itinavis 插件

Windows 便携版将插件存放在 `app/plugins/` 中，安装版将插件存放在可执行文件旁的 `plugins/` 目录中。macOS 使用 `Itinavis.app/Contents/MacOS/plugins/`，Linux 将插件打包在 AppImage 中。如需自选插件组合，请在[本地构建](docs/BUILD.zh.md#本地构建)。请仅加载可信的库。更改模块或启用列表后，请重启应用。

## 选择插件组合

- **设置 > 插件** 先列出内置模块，再列出外部模块。每组都按显示名称排序。可以按名称、ID、类型或依赖项搜索。复选框决定下次启动时是否加载，状态则反映当前会话的情况。缺少必需的依赖项会阻止相应模块加载。可选依赖项可用时，会提供额外功能。
- 点击 **插件** 可管理所有模块。点击 **插件** 旁的箭头，只会列出有可用设置的模块。点击模块名称或相应行中的 **插件设置** 即可打开设置。使用下拉列表切换模块。应用更改后，请重新打开预览。取消时会保留上次应用的设置。
- 如果某个服务提供模块加载失败，其他模块仍可使用。恢复的标签页会显示缺失的插件 ID。恢复或启用该模块并重启应用后，即可再次使用此标签页。
- 运行 `itinavis-cli plugins` 可输出相同的插件注册表。用 `--workspace DIRECTORY` 或 `--portable` 选择配置。要仅为单个进程禁用指定模块，可设置 `ITINAVIS_DISABLE_PLUGINS=ssh,s3`。
- 发行包包含相应平台的所有模块，可在设置中选择要启用的模块。SFTP 依赖 SSH。HTTP 需要 WebDAV 和共享网络服务。S3 和 WebDAV 也需要该网络服务。

两种软件包提供相同的图形界面和命令行可执行文件。内置功能包括本地文件、本地 Shell、文本和十六进制预览、语法高亮、搜索、编辑、传输、串口、TCP、Telnet 和 rclone 适配器。该适配器需要单独安装 rclone 可执行文件。可在 **设置 > 插件** 中禁用内置工具。本地文件和终端界面始终可用。

| 模块 ID | 安装后的库名称（不含扩展名） | 用途 |
| --- | --- | --- |
| `ssh` | `terminal-ssh` | SSH 会话和命令 |
| `sftp` | `filesystem-sftp` | 通过 SSH 访问远程文件。需要 `ssh`。 |
| `network` | `service-network` | 共享 HTTP 客户端。没有独立的标签页、命令或设置。 |
| `s3`, `webdav` | `filesystem-s3`, `filesystem-webdav` | 对象存储和 WebDAV。两者都需要 `network`。 |
| `ftp` | `filesystem-ftp` | FTP 和 FTPS。不依赖 `network`。 |
| `http` | `filesystem-http` | HTTP 和 HTTPS 文件。需要 `webdav`。 |
| `sql`, `import` | `interface-sql`, `interface-import` | SQLite 查询，以及导入 INI 设置和 XML 会话 |
| `analysis` | `multi-analysis` | 磁盘使用情况数据和空间分布图布局 |
| `json`, `toml`, `yaml`, `markdown` | `viewer-json`, `viewer-toml`, `viewer-yaml`, `viewer-markdown` | 各自独立的文档格式化预览 |
| `image`, `pdf` | `viewer-image`, `viewer-pdf` | 静态图像和 PDF 页面。PDF 仅在 Windows 上可用。 |
| `table` | `viewer-table` | 对 CSV、TSV 和 JSON Lines 进行排序和筛选 |
| `web` | `viewer-web` | 格式化 JavaScript 和 CSS，读取相邻的源码映射文件 |
| `svg` | `viewer-svg` | 静态 SVG 渲染及 XML 源文件视图 |
| `compat` | `multi-compat` | Windows 上的 WCX、WFX、WLX 和 WDX |

每个查看器插件都依赖内置的 `viewer`。即使禁用格式化插件，F3 和 Ctrl+Q 仍可显示源文件和语法高亮。缺少媒体插件时，查看器仍可用文本或十六进制显示文件开头的内容。Markdown 大纲和表格都在原生查看器中运行。`sdk/examples` 下的独立程序演示了可执行程序协议。有关如何将自定义扩展名关联到现有语言，或提供自定义语法标记，请参阅[查看器 SDK](sdk/itinavis-viewer-sdk/README.zh.md)。

**import** 插件支持两种格式。打开 **查看 > 设置 > 导入设置**（macOS 上为 **Itinavis > 导入设置**），即可选择 INI 文件及其编码，或从 XML 导入服务器配置。也可以通过 **文件 > 网络 > 从 XML 导入服务器** 打开 XML 预览。每条被跳过的配置都会标明不可用的提供模块。组合会话仍可使用其余可用通道。请检查所选行并手动应用更改。打开预览不会连接到服务器。

## Windows 模块

将 `multi-compat.dll` 与其他插件安装在一起。将可信的 WCX、WFX、WLX 或 WDX 库及其依赖项放在 `plugins/` 或其下一级子文件夹中。系统也会识别以 `64` 结尾的扩展名。请将 `itinavis-cli.exe` 与桌面应用放在同一目录中。重启后，在“设置”中检查插件列表。例如，`demo.wcx64` 会显示为 `wcx-demo`。同一格式的不同模块须使用不同的文件名。DLL 架构必须与应用匹配。扫描插件时会检查 PE 文件头。缺少 DLL 依赖项或导出符号的问题可能要到首次使用时才会显现。

- **WCX**。选择本地压缩包，从“工具”菜单运行该模块。压缩包将作为只读文件夹打开，可从中复制文件或目录。
- **WFX**。从同一菜单打开提供模块的根目录，即可浏览和读取文件。不支持密码提示、提供模块的交互式对话框和写入操作。
- **WLX**。选择本地文件并从菜单启动查看器，或为其关联扩展名以便使用 F3 打开。查看器会打开单独的窗口。
- **WDX**。选择本地文件以检查其字段。可在“本地文件列”设置中添加模块提供的字段。

这些库在单独的进程中运行，可以访问当前用户的数据。请仅安装可信模块。WCX、WFX 和 WDX 的每个请求限时 15 秒，每次都从初始状态开始。密码回调、分卷压缩包等高级操作可能不可用。兼容范围限于上面列出的操作。成功注册并不能保证所有版本都能正常工作。

## 添加可执行程序插件

在 `plugins/` 下创建以插件 ID 命名的目录。将 UTF-8 编码的 `plugin.json` 和与指定基本名称相符的可执行文件放入该目录。在 Windows 上，若省略 `.exe`，宿主会自动补上。在 Unix 上，请设置可执行权限。请仅安装可信程序。插件以当前用户的权限运行。宿主在启动时读取可执行程序的清单。原生库在应用进程内运行。

```json
{
  "api": 1,
  "id": "file-info",
  "kind": "interface",
  "name": {
    "en": "File information",
    "ru": "Сведения о файле",
    "zh": "文件信息"
  },
  "description": {
    "en": "Show the path and size of a selected local file.",
    "ru": "Показ пути и размера выбранного локального файла.",
    "zh": "显示所选本地文件的路径和大小。"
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
        "ru": "Скрывать путь к папке",
        "zh": "隐藏上级目录"
      },
      "default": false
    }
  ]
}
```

插件通过 `name` 和 `description` 提供译文，各个设置项也采用相同方式。要显示复选框，请将 `default` 设为布尔值。要显示文本框，请将其设为字符串。对于固定选项列表，请添加 `choices`，其中每个选项包含稳定的 `value` 字符串和本地化的 `name` 对象。宿主将每个工作区的值保存在各自的 `plugin-settings.json` 文件中。这些字段只能用于非机密的偏好设置。可执行程序通过 `ITINAVIS_PLUGIN_SETTINGS` 接收包含自身设置的 JSON 对象。Rust 程序可以调用 `itinavis_plugin_sdk::settings()`。使用 `title` 或旧版 `lister` 类型的清单仍可加载。

运行 `cargo build -p itinavis-plugin-sdk --example file-info` 构建示例。将 `target/debug/examples/` 中的程序和 `sdk/itinavis-plugin-sdk/examples/` 中的清单复制到 `plugins/file-info/`。重启后打开 **工具 > 文件信息**。Rust 辅助函数 `itinavis_plugin_sdk::run` 处理一个请求并返回字节数据。任何编程语言都可以实现此协议。

ID 只能包含小写 ASCII 字母、数字和连字符，最长 64 个字符，且必须唯一。程序必须位于插件目录中。使用 `extensions` 指定不带点的文件扩展名。注册表会拒绝无效的清单、未知的 API 版本、缺少可执行文件的插件以及试图覆盖保留 ID 的插件。

| 类型 | 调用方式和返回结果 |
| --- | --- |
| `interface` | “工具”菜单中的命令接收 `{"op":"menu","path":null}` 或当前本地文件的路径。返回 UTF-8 文本。 |
| `content` | 手动调用的文件检查器接收 `{"op":"content","path":"..."}`。返回供对话框显示的 UTF-8 文本。下文介绍了可选的空间分布图适配器。 |
| `archive` | 指定 `extensions`，例如 `["zip"]`。在当前标签页中将所选本地压缩包作为只读文件夹打开。 |
| `filesystem` | 在文件标签页中打开只读虚拟根目录。 |
| `terminal` | 在交互式 PTY 中运行本地程序。终端输入和输出直接交给该程序。 |
| `viewer` | 需要 `viewer`。支持文本、结构化预览和语法高亮。启用外部查看器后，F3 优先使用明确指定的关联。请参阅[查看器指南](docs/USER_GUIDE.zh.md#查看器和分析)。 |

`interface` 类型用于扩展用户界面。API v1 支持菜单命令。此类型计划支持主题和其他外观设置。使用 `"kind":"menu"` 的现有清单仍可加载，并显示为 `interface`。

界面、内容、压缩包和文件系统插件程序接收参数 `itinavis-plugin-v1`，再从标准输入读取一个 JSON 请求，随后收到 EOF。程序应将字节数据写入标准输出，并以代码 0 退出。请求最大为 64 KiB，文本响应最大为 256 KiB，每次调用限时 15 秒。宿主将响应文本视为数据，不会执行其中的内容。

虚拟文件夹收到 `{"op":"list","path":"/"}` 后，返回 JSON 数组，例如 `[{"name":"docs","kind":"folder"},{"name":"note.txt","kind":"file","size":3}]`。名称必须对应直接子项且互不重复。对于 `{"op":"read","path":"/note.txt"}` 这样的请求，程序返回原始字节。压缩包请求还包含本地压缩包的绝对路径 `archive`。每次列举最多返回 100,000 行、8 MiB 数据，每个文件最多 64 MiB，每条路径按 UTF-8 编码最多 4,096 字节。参见 `sdk/examples/zip` 和 `sdk/examples/virtual-files`。在 Windows 上，运行 `./packaging/Test-PluginSdk.ps1` 可构建这两个示例，并通过应用适配器读取其数据。

## 文件夹总大小和空间分布图

按 Space 键或运行 `itinavis-cli analyze . --depth 0` 可计算汇总数据。本地扫描以流式方式读取目录条目。若缓存中只有总大小，首次详细分析时需重新扫描。生成的分布图可用于查询总大小和查看各级子目录。

要安装提供空间分布图的插件，请指定 `"kind":"content","adapter":"size-map"` 和可执行文件的基本名称，并安装 `analysis` 模块。按 ID 排序后，第一个已启用的提供程序负责处理本地分布图。可用 `ITINAVIS_SIZE_ANALYZER` 覆盖这一选择。程序必须接受参数 `--no-gui --max-depth 0 --scan <folder> --export <report.csv>`，输出类似 `5 files, 3 folders, 1234 logical bytes, 0 scan errors` 的摘要，并导出 `path`、`kind` 和 `logical_bytes` 三列。报告应包含根目录的绝对路径及其所有下级项目。类型为 `file` 和 `directory`。宿主会删除临时报告。

## 在原生插件间共享服务

从旧版软件包升级时，请一起更新应用程序和网络模块。选择性构建命令（例如 macOS/Linux 上的 `uv run packaging/build.py plugins --name http` 或 Windows 上的 `./packaging/Build-Plugins.ps1 -Name http`）会按依赖顺序部署 `network`、`webdav` 和 `http`。禁用 `network` 后，S3、WebDAV 和 HTTP 将在下次启动时被阻止加载。FTP、FTPS、SSH 和 SFTP 均不依赖此模块。

图形界面和命令行程序分别通过 `itinavis-tls-sdk` 为各自的进程提供 TLS 客户端。内置实现负责 Rustls、Ring、证书验证和 TLS 会话，插件负责套接字。HTTP 服务通过 `itinavis-network-sdk` 提供一个共用的运行时、相互独立的连接池和流式响应。调用方控制凭据、请求签名和重定向。网络服务会处理敏感的标头和数据，因此请仅安装可信模块。SSH 使用自身的协议实现。渲染由图形界面应用负责。

要提供共享操作，请注册一个原生槽位，并导出带版本号的 C 入口点，使其返回函数表。仅提供服务的模块使用 `service` 类型。承担其他职责的模块也可对外提供服务。请参阅源码树中的 `plugins/network-plugin/register.rs` 和 `sdk/itinavis-network-sdk/src/abi.rs`。

在使用服务的插件的 `register.rs` 中，通过 `requires` 或 `optional` 声明每个直接使用的服务提供模块。每个原生客户端都应包含一次 `itinavis_plugins::export_host_bridge!();`。使用 `itinavis_plugins::client` 执行策略检查和分派，以便由应用负责查找注册表。完成查找后，请使用服务 SDK。对于已启用的直接依赖项，SDK 绑定调用 `service_symbol`，对于宿主服务则调用 `builtin_service`。这些不安全调用必须使用完全匹配的 C 函数签名。切勿跨边界传递 Rust 对象。句柄必须由分配它的模块释放。缺少可选服务时不会返回入口点。缺少必需服务或出现循环依赖时，只有受影响的模块会被阻止加载。在独立的 Rust 宿主中，请先调用 `itinavis_network_tls::install()`，再使用这些 SDK。如果仅使用明文 HTTP，调用 `itinavis_plugins::registry()` 也已足够。

## 添加原生侧边栏分区

在 `register!` 中，紧挨着 `requires` 之前插入 `sidebar: include_bytes!("sidebar.json"),`。重新构建模块并重启 Itinavis。各分区会显示在内置按钮之后。应用负责处理焦点、导航、固定和显示状态。此可选的 ABI v1 查询独立于 `metadata`。现有模块可以省略它。

在本例中，插件会添加 **任务** 分区。其 `handler` 必须支持 `refresh` 操作。

```json
[
  {
    "id": "jobs",
    "title": { "en": "Jobs", "ru": "Задания", "zh": "任务" },
    "icon": "list",
    "items": [
      { "id": "refresh", "title": { "en": "Refresh", "ru": "Обновить", "zh": "刷新" }, "action": "refresh" }
    ]
  }
]
```

- UTF-8 编码的数组大小不得超过 64 KiB。使用稳定的 ID，长度为 1-64 个字符，可以包含 ASCII 字母、数字、点、下划线或连字符。分区 ID 在同一插件内必须唯一，项目 ID 在同一分区的所有层级中必须唯一。布局按插件 ID 和分区 ID 保存固定状态。
- 每个标题至少提供一种译文。宿主依次尝试当前区域语言、基础语言、英语和第一种可用的译文。分区图标可选 `import`、`folder`、`list`、`database`、`terminal` 或 `bookmark`。
- 每个分区都必须有非空的 `items` 列表。分组必须有非空的 `children` 列表，其中的项目采用相同格式，全部层级合计最多八层。叶节点必须且只能指定 `menu` 和 `action` 中的一项。菜单名称必须由该插件注册。标准的命令可用性检查仍然适用。
- 对于 `"action": "refresh"` 这样的插件操作，请遵循相同的标识符规则，并在 `register!` 中提供 `handler`。宿主会在工作线程上调用该处理函数，传入 `sdk::SIDEBAR_ACTION` 和 `sdk::symbol("refresh")`。成功时返回 `1`。无效的注册信息会阻止模块加载。

## 更新原生模块

在 macOS 和 Linux 上，请在测试前运行 `uv run packaging/build.py plugins`。使用 `--release` 构建发布版本，使用 `--offline` 采用缓存的依赖项，或使用 `--name ssh` 仅构建一个插件。在 Windows 上，请运行 `./packaging/Build-Plugins.ps1` 并指定 `-Release`、`-Offline` 或 `-Name ssh`。脚本将库安装到所选 Cargo 构建配置的 `plugins/` 目录。重启 Itinavis 即可加载新版本。

`crates/` 包含宿主、命令行程序、配置和运行时注册表。SDK 的 crate 和原生接口约定位于 `sdk/` 中。内置模块将元数据和实现一起存放在 `internal_plugins/` 中。在 `plugins/` 中，相关 crate 共享同一前缀，例如 `ssh`、`ssh-client` 和 `ssh-plugin`。原生提供模块通过 `register!` 将 `metadata.json` 嵌入库中。请在 `kinds` 中列出所有支持的类型。原生代码可以通过 `sdk::setting` 和 `sdk::setting_bool` 读取当前偏好设置。

每个原生模块都在 `plugins/<id>-plugin/register.rs` 中注册。其类型和稳定 ID 在 `sdk/native/plugin.rs` 中定义。安装后的库以 `<type>-<id>` 命名，在 Windows 上使用 `.dll` 扩展名，在 macOS 上使用 `.dylib`，在 Linux 上使用 `.so`。支持多种类型的模块使用 `multi`。例如，在 Windows 上，JSON 查看器安装后的文件名为 `viewer-json.dll`。在设置、依赖项和构建命令中仍使用 ID `json`。Windows 安装程序在更新时会迁移受管理的库，并保留自定义文件。

注册 ABI 和模块接口约定位于 `sdk/native/`。文件系统 ABI 定义在 `sdk/itinavis-fs-sdk/src/lib.rs` 中。借助 `sdk/itinavis-ssh-api/src/channel.rs` 中的通道接口，SFTP 可以使用已通过身份验证的 SSH 连接。

宿主会检查模块 ID、ABI 和必需的操作。带版本号的入口点使用整数、借用的字节数据、回调和不透明句柄。Rust 对象保留在拥有它们的组件内。例如，XML 读取器借用输入字节，再将结构化预览返回给宿主以供检查。第三方提供程序无需预留原生槽位即可使用可执行程序 SDK。
