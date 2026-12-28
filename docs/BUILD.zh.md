[English](BUILD.md) | [Русский](BUILD.ru.md) | 简体中文

# 构建和测试 Itinavis

[Itinavis](../README.zh.md) · [用户指南](USER_GUIDE.zh.md) · [插件](../PLUGINS.zh.md)

## 运行

按照 [Windows](#windows)、[macOS](#macos) 或 [Linux](#linux) 的说明准备环境。在仓库根目录下为当前平台构建一次调试版插件。

- Windows（PowerShell 7）- `./packaging/Build-Plugins.ps1`
- macOS 和 Linux（终端）- `uv run packaging/build.py plugins`

运行 `cargo run --locked -p itinavis-ui` 启动应用。

在 Cargo 命令末尾添加 `-- "path/to/folder"` 可指定启动目录。修改界面后，只需重新运行这条 Cargo 命令。有关发布版构建、单独构建插件和打包的说明，请参阅[本地构建](#本地构建)。

## 本地构建

安装 [Rust 和 Cargo](https://rust-lang.org/tools/install/) 1.100 或更高版本以及 [uv](https://docs.astral.sh/uv/getting-started/installation/)。在包含工作区 `Cargo.toml` 的目录中运行命令。在这三个平台上，`uv run` 都会从各个脚本中读取 Python 版本和依赖项，并自动管理运行环境。

```sh
rustc -vV
cargo --version
uv --version
```

### Windows

安装 [PowerShell 7](https://learn.microsoft.com/en-us/powershell/scripting/install/install-powershell-on-windows)、Visual Studio 生成工具、Windows SDK 和 CMake。安装 Visual Studio 生成工具时，勾选**使用 C++ 的桌面开发**工作负载。确认 `cmake --version` 能正常运行，并且 Rust 主机三元组以 `windows-msvc` 结尾。如果系统优先使用旧版 Rust，请用 `Get-Command rustc,cargo -All` 检查路径。使用 rustup 时，请将 `$HOME\.cargo\bin` 放在 `PATH` 的首位，并选择最新的 MSVC 工具链。

### macOS

根据 [GPUI Kit 的系统要求](https://gpui-kit.com/docs/installation/)，需要 macOS 15 或更高版本。必要时运行 `xcode-select --install`。使用 `xcode-select -p` 检查开发者工具。

在“终端”中，查看 `host` 行，该行位于 `rustc -vV` 的输出中。在搭载 Apple 芯片的 Mac 上，应使用 `aarch64-apple-darwin`。请在同一个 Shell 中为同一架构构建应用和插件。打包脚本使用主机架构，因此请省略 `--target`。以下命令可直接在 zsh 中运行。

### Linux

在 Ubuntu 24.04 上，安装以下软件包。在其他发行版上，安装对应的开发包。要启动图形界面，请使用运行 X11 或 Wayland 的图形会话，并确保 Vulkan 驱动程序正常工作。

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libasound2-dev libfontconfig1-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev libssl-dev \
  libzstd-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libx11-xcb-dev \
  libclang-dev libudev-dev xdg-utils
```

### 构建并启动发布版

在三个平台上，都请先关闭要重新构建的应用实例。构建图形界面（UI）、命令行工具（CLI）和原生插件，然后检查插件注册表。

**macOS 和 Linux**

```sh
cargo build --locked --release -p itinavis-ui -p itinavis-cli
uv run packaging/build.py plugins --release
./target/release/itinavis-cli plugins
./target/release/itinavis-ui
```

**Windows**

```powershell
cargo build --locked --release -p itinavis-ui -p itinavis-cli
./packaging/Build-Plugins.ps1 -Release
./target/release/itinavis-cli.exe plugins
./target/release/itinavis-ui.exe
```

Windows 可执行文件以 `.exe` 为后缀。脚本会将 `.dll`（Windows）、`.dylib`（macOS）或 `.so`（Linux）文件放入 `target/release/plugins/`。仅运行 Cargo 构建命令不会将这些文件放到该目录。`pdf` 和 `compat` 插件仅支持 Windows。也可在**设置 > 插件**中查看已加载的模块。

### 需要重新构建哪些组件

| 更改内容 | 发布版构建命令 |
| --- | --- |
| 界面或内置模块，包括文件、终端和批量重命名 | `cargo build --locked --release -p itinavis-ui` |
| CLI | `cargo build --locked --release -p itinavis-cli` |
| SSH 插件 | macOS/Linux - `uv run packaging/build.py plugins --release --name ssh`。Windows - `./packaging/Build-Plugins.ps1 -Release -Name ssh`。 |
| SFTP 及其依赖的 SSH 插件 | macOS/Linux - `uv run packaging/build.py plugins --release --name sftp`。Windows - `./packaging/Build-Plugins.ps1 -Release -Name sftp`。 |
| 共享插件 SDK 或宿主接口 | 重新执行上面的完整发布版构建步骤。 |

开发时，省略 `--release` 和 `-Release`。调试版应用从 `target/debug/plugins/` 加载插件。构建一次这些插件后，就可以从 IDE 运行 `itinavis-ui` 或使用[调试版启动命令](#运行)。更新插件后请重启应用。

### 打包

构建发布版后，运行 `uv run packaging/build.py package`。脚本会对照 Cargo 构建产物检查插件，并将安装包和 SHA-256 校验和写入 `target/packages/`。在任意平台上都可运行 `uv run packaging/test_packages.py -v` 测试打包脚本。

- **Windows x64** - 安装 .NET SDK 8 或更高版本，并用 `dotnet --list-sdks` 检查。首次运行时，脚本会从 NuGet 将 WiX 5.0.2、其扩展和内嵌安装向导所需的 DTF 库下载到 `target/release/wix/`。后续构建会复用本地工具。构建安装向导还需要 Windows .NET Framework 4.x 的 C# 编译器。制作便携版 ZIP 时，会从 Visual Studio 的 x64 可再发行组件目录中获取 `vcruntime140.dll`。可设置 `VCToolsRedistDir` 来替代 `vswhere` 自动检测到的路径。必要时，MSI 安装程序会提供下载 Microsoft x64 运行库的选项。PowerShell 包装脚本 `./packaging/Package.ps1` 通过 uv 运行相同的命令。验证时，脚本会解包 MSI 而不执行安装，并运行便携版 ZIP 中的 CLI 以检查其配置。
- **macOS ARM64** - uv 会准备 `dmgbuild`、`ds-store` 和 `mac-alias`，所需的元数据来自 `packaging/build.py`。脚本会对应用进行临时签名（ad hoc），并为所有语言生成一个 DMG。AppKit 负责绘制箭头，并为**应用程序**替身设置系统文件夹图标。脚本会挂载磁盘映像并检查签名、插件、“访达”窗口布局、替身名称、图标和目标位置（`/Applications`）。Developer ID 签名和 Apple 公证需另行完成。
- **Linux x64** - 在 Debian 或 Ubuntu 上安装 `squashfs-tools` 和 `patchelf`。运行 `uv run packaging/build.py package`。脚本会下载 [AppImage 运行时](https://github.com/AppImage/type2-runtime/releases/tag/20251108)，验证 SHA-256 校验和，并在不使用 FUSE 的情况下运行映像。要离线打包，请将 `ITINAVIS_APPIMAGE_RUNTIME` 设为指定版本的 `runtime-x86_64` 文件路径。

如果本地构建不需要可选插件，请在 PowerShell 命令中添加 `-CoreOnly`，或将 `--core-only` 与 `uv run` 一起使用。正式发布的版本包含所有受支持的插件。

### 为安装包签名

1. 在 Windows 上，打包脚本会先使用专为本次构建生成的 Itinavis 自签名证书为 MSI 签名，再计算 SHA-256 校验和。要复用 `CurrentUser\My` 中带私钥的代码签名证书，请将 `ITINAVIS_CERT_THUMBPRINT` 设为该证书的指纹。在**属性 > 数字签名**中检查签名。自签名证书无法建立公共信任。
2. 所有平台均须使用同一个 32 字节的 `packaging/update.pub` 文件进行构建。只有发布主机需要对应的 Ed25519 私钥。请妥善备份 `private/update.key`，或通过 `ITINAVIS_UPDATE_KEY` 提供私钥的 Base64 编码内容。使用 GitHub Actions 时，请为发布作业配置此密钥。切勿将其包含在构建产物、归档或提交中。要独立分发应用，请在你的复刻仓库中移除公钥，首次构建前运行一次 `uv run packaging/signing.py init`。已有客户端仅接受其原始密钥。
3. 每个更新签名都覆盖最终文件的 SHA-256 校验和行（小写十六进制校验和、两个空格、准确的文件名、LF 换行符）。要验证已有签名，请将二进制 `.sig` 文件与安装包放在同一目录下，运行 `uv run packaging/signing.py verify PATH_TO_PACKAGE`。此操作仅需公钥。文件名、内容或签名只要有一项被更改，验证就应失败。

## 通过标签发布版本

标签必须与工作区版本一致，例如 `v0.5.0`。使用附注标签提供更新说明。推送新的 `v*` 标签会触发标签所指向提交中的[工作流](../.github/workflows/ci.yml)。推送分支和提交拉取请求不会触发该工作流。

### 应用如何选择版本

1. 发布稳定版时，请使用不带额外标记的 `vX.Y.Z` 标签和发布工具生成的标题 `Itinavis X.Y.Z`。将更新说明写在描述中。客户端也接受空标题或与标签匹配的版本号，可以带有 `Itinavis `、`v` 和 ` Stable` 或 ` (Stable)` 标记。其他标题、草稿、预发布版本以及仅提供预览构建的版本都会被排除。
2. 客户端会在启动时、之后每隔四小时以及用户手动检查时，同时查询备用来源的已签名索引和[已发布的版本](https://github.com/Vitalick/itinavis/releases)。每次连接的超时时间为两秒，整个检查限时 20 秒。一个来源不可用时，另一个仍可提供更新。客户端会在各个分支中选择已通过验证且版本号最高的稳定版。即使旧分支的补丁版发布得更晚，也不会取代版本号更高的版本。
3. 必须保留完整准确的 `Itinavis-X.Y.Z-stable-<target>.<extension>` 文件名及对应的 `.sig` 文件。例如，Windows 便携版归档以 `.portable.zip` 结尾。选择来源前，应用会根据发布文件的 SHA-256 摘要和文件名验证签名。安装前还会再次验证下载的字节内容。

### 准备备用更新源

1. 在发布主机上，收集同一稳定版附注标签对应的三个平台构建包，按上文所述配置签名密钥。在 `uv run packaging/distribute.py website v0.5.0` 中替换为实际标签后运行该命令。此命令只准备本地文件。
2. 在 `target/releases/updates/` 下保留之前的版本文件夹。命令会验证其签名，并拒绝对已有版本的更改。在 `index.json`（架构版本 2）中，每一项仅列出 `version` 和 `branch`，例如 `0.5.0` 和 `0.5.x`。
3. 检查与四个安装包放在一起的 `v0.5.0/metadata.json`（架构版本 1）。该文件包含版本号、分支、更新说明和 `assets` 列表，列表中记录每个文件的名称、字节大小和 SHA-256 摘要。命令会分别从标签附注中带下划线标题的 **Changes since v…**、**Изменения с v…** 和 **自 v… 以来的更改** 三节提取 `notes.en`、`notes.ru` 和 `notes.zh`。请核对这三段文本。GitHub 保留一份统一的版本描述。
4. 每个 JSON 文件和安装包都有独立的 `.sig` 签名。运行 `uv run packaging/signing.py verify target/releases/updates/index.json target/releases/updates/v0.5.0/metadata.json`。通过 HTTPS 在 `/updates/` 路径下提供此目录的内容。先上传各版本文件夹，再同时切换 `index.json` 和 `index.json.sig`。GET 请求成功时应返回文件的原始字节。无需提供目录列表。
5. 检查请求日志。应用会获取 `index.json` 及其签名。如果有新版本，还会获取 `metadata.json`、该文件的签名，以及与当前操作系统和架构匹配的安装包签名。确认安装前，应用不会请求安装包本身。安装时，请检查下载文件的大小和签名。
6. 用较旧版本的应用重复测试。应用会获取最新稳定版的元数据，验证签名、版本号和分支后再提供安装包。应用会比较两个来源，如版本相同则优先使用备用来源。如果下载失败，可从 GitHub 获取版本、大小和签名完全一致的安装包。

### 在 GitHub 上手动运行构建

请勿设置 `TAG_APPROVAL_ENABLED`。推送标签时，GitHub 会跳过所有作业，不会分配运行器。已跳过的运行没有审批按钮。准备好后，请另行启动一次工作流。

1. 打开 [Actions > Build and verify Itinavis](https://github.com/Vitalick/itinavis/actions/workflows/ci.yml)，点击运行列表上方的 **Run workflow**。
2. 工作流分支保留默认选项（`master`）。在 **Existing release tag (e.g. v0.5.0)** 中输入已存在于 GitHub 上的标签。
3. 在 **Build target** 下选择 `windows`、`linux`、`macos` 或 `all`（默认值）。
4. 如果只需构建，请勿勾选 **Publish after all three builds pass**。要发布版本，请选择 `all` 并勾选此项。点击 **Run workflow**。

如果看不到该按钮，请确认 Actions 已启用、你的账户拥有写入权限，且默认分支包含 [`workflow_dispatch`](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow)。手动运行使用 `manual-build`，无需配置 `tag-approval`。

此工作流使用 GitHub 托管的标准运行器。[GitHub 为公共仓库免费提供计算资源](https://docs.github.com/en/billing/concepts/product-billing/github-actions)。私有仓库会消耗仓库所有者套餐内的额度，超出部分可能会产生费用。

### 在 GitHub 上审批构建

使用此选项可以在推送标签后一次性批准**三个平台的构建和版本发布**。

GitHub Free 的私有仓库不支持 **Environments**。Pro 和 Team 套餐支持在私有仓库中使用环境，但在这两种套餐下，**Required reviewers** [仅对公共仓库开放](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments)。如果没有此选项，请勿设置 `TAG_APPROVAL_ENABLED`，请按上文所述手动运行。

1. 以仓库管理员身份打开 **Settings > Environments**。选择 `tag-approval`，或点击 **New environment**，输入 `tag-approval` 并点击 **Configure environment**。
2. 启用 **Required reviewers** 并添加自己的账户。若要自行审批自己推送的标签，请勿勾选 **Prevent self-review**。点击 **Save protection rules**。
3. 保存规则后，再打开 **Settings > Secrets and variables > Actions > Variables**。点击 [**New repository variable**](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-variables#creating-configuration-variables-for-a-repository)，将 **Name** 设为 `TAG_APPROVAL_ENABLED`，将 **Value** 设为 `true`，然后点击 **Add variable**。
4. 推送新标签。在 **Actions > Build and verify Itinavis** 下打开等待审批的工作流运行。点击 [**Review deployments**](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/review-deployments)，选择 `tag-approval`，然后点击 **Approve and deploy**。第一个作业会先等待审批，通过后才会占用运行器。构建和检查全部通过后即会发布版本。

**停用规则或删除环境前，请先移除该变量。** 如果变量设为 `true` 且没有保护规则，新标签可能会自动触发构建和发布。

### 在本地构建，无需托管运行器

按上文的要求准备本地环境，并在 Windows 上使用处于 Linux 容器模式的 Docker Desktop。请勿设置 `TAG_APPROVAL_ENABLED`，或让受保护的标签工作流保持待审批状态。在两台计算机上获取同一个可信标签。工具会从该标签创建独立副本并构建应用和插件。本地修改不会包含在构建中。

在 Windows 上，使用 MSVC 构建 Windows x64 版本，在 Docker 中构建 Linux x64 版本。

```powershell
git fetch origin tag v0.5.0
uv run packaging/distribute.py build v0.5.0 --platform windows-linux
```

在搭载 Apple 芯片的 Mac 上构建 macOS 版本。脚本会使用 uv 准备 [DMG 工具](#打包)。

```sh
git fetch origin tag v0.5.0
uv run packaging/distribute.py build v0.5.0 --platform macos
```

将 Mac 上的 `target/releases/v0.5.0/v0.5.0-aarch64-apple-darwin.zip` 复制到 Windows 上的同一文件夹中。请保持压缩包原样，不要解压。如果只需重新构建一个平台的版本，请选择 `--platform windows`、`linux` 或 `macos`。也可在 Linux x64 上原生构建 Linux 版本。

在发布计算机上配置[签名密钥](#为安装包签名)，发布前先运行离线检查。

```powershell
uv run packaging/distribute.py verify v0.5.0
gh auth login
uv run packaging/distribute.py publish v0.5.0
```

两条分发命令都会检查构建包中的提交、安装包格式和 SHA-256 校验和。如果 Mac 构建包位于其他文件夹中，请使用 `--macos PATH`。

- `verify` 会在临时目录中为全部四个安装包签名，使用 `packaging/update.pub` 逐一验证签名并报告 `4 update signatures`。构建包保持不变，验证过程中不会连接 GitHub。
- 要检查已有签名，请运行 `uv run packaging/distribute.py verify v0.5.0 --signed-packages PATH`，并指定包含四个安装包及其四个 `.sig` 文件的目录。此操作仅需公钥。如果有签名缺失或无效，检查会停止，不会为任何文件签名。
- `publish` 要求远程仓库中已存在对应标签，且 GitHub CLI 拥有写入权限。该命令会再次为安装包签名并验证签名，创建或更新发布草稿，然后自动下载全部八个文件。在公开发布前，命令会验证签名并将文件与本地副本进行比较。如果检查失败，草稿会保持未发布状态。已发布的版本受保护。使用 `v0.5.0-rc.1` 等标签会生成预览版。

## 组件和测试

宿主程序位于 `crates/`，SDK 位于 `sdk/`，内置插件位于 `internal_plugins/`，单独安装的插件位于 `plugins/`。有关元数据、翻译、设置和依赖项，请参阅[插件指南](../PLUGINS.zh.md)。

| Crate | 职责 |
| --- | --- |
| `itinavis-ui` | GPUI Kit 窗口、键盘命令、传输面板、偏好设置和终端显示。 |
| `itinavis` | 递归窗格布局和翻译。 |
| `itinavis-config` | 配置文件、原子写入和文件夹书签。 |
| `itinavis-files` / `itinavis-files-ui` | 文件源、文件操作、虚拟化列表、筛选和导航。 |
| `itinavis-ssh-client` / `itinavis-ssh-api` | 客户端适配器和共享的 SSH 类型。 |
| `itinavis-ssh-plugin` / `itinavis-ssh` | SSH 身份验证、命令和交互式 PTY 通道。 |
| `itinavis-sftp-plugin` | 通过 SSH 访问远程文件。 |
| `itinavis-s3-plugin` / `itinavis-s3` | 为 S3 请求签名，并将对象键映射到文件窗格。 |
| `itinavis-import-plugin` / `itinavis-sql-plugin` | 导入 INI 设置和 XML 配置，以及执行只读数据库查询。 |
| `itinavis-ftp` / `itinavis-webdav` / `itinavis-rclone` | FTP、FTPS、WebDAV、HTTP 和外部存储。 |
| `itinavis-terminal-local` | 本地 Shell、管道、网络连接和串行设备。 |
| `itinavis-cli` | 命令行、同步计划、监控和计划任务。 |
| `itinavis-plugins` / `itinavis-plugin-sdk` | 可执行插件的运行时注册表和 SDK。 |
| `itinavis-table-plugin` / `itinavis-web-plugin` | CSV、TSV、JSON Lines 和 JS/CSS 格式化。 |
| `itinavis-terminal` | 终端配色方案和当前可见屏幕的文本样式。 |
| `itinavis-viewer-sdk` / `itinavis-markdown-plugin` | 预览协议和 Markdown 大纲。 |
| `itinavis-viewer` / `itinavis-viewer-ui` | 流式预览、外部查看器、Windows 插件宿主和预览窗格。 |
| `itinavis-analysis` | 分析器接口、进度、取消操作和目录大小计算。 |

[翻译目录](../crates/itinavis/locales/)中的每个模块都包含 `en.yml`、`ru.yml` 和 `zh.yml` 三个文件。三个文件应使用相同的嵌套 YAML 键。例如，`label("search.content.regex")` 会按 `search` → `content` → `regex` 的顺序在 `search/` 模块中查找文本。查找路径仅由 YAML 键组成。持久化存储的标识符应与翻译键分开。运行 `cargo test -p itinavis --test locales` 检查翻译目录。

要添加存储服务，请实现 `FileSource`。要注册流式格式，请实现 `PreviewHandler` 并调用 `Viewer::register`。要添加扫描器，请实现 `Analyzer`。运行测试套件前，请先准备好原生库。如果 Cargo 已缓存全部依赖项，在 macOS 和 Linux 上可为构建脚本添加 `--offline`，在 Windows 上可添加 `-Offline`。

**macOS 和 Linux**

```sh
uv run packaging/build.py plugins
uv run packaging/check_dependencies.py
cargo test --locked --workspace --all-features
```

要检查 APFS 上的目录别名，请先运行 `cargo build --locked -p itinavis-cli`，再运行 `uv run testing/check_disk_usage.py /`。脚本会将 CLI 统计的总数与独立扫描的结果进行比较。独立扫描根据设备和 inode 的组合识别目录，每个目录只访问一次。逻辑字节数、文件数和文件夹数应一致。请检查跳过的项目数，并考虑两次扫描之间文件可能发生的变化。在 Linux 上，请传入一个包含同一目录的两处绑定挂载的测试目录树，以此替代 `/`。

**Windows**

```powershell
./packaging/Build-Plugins.ps1
./packaging/Test-PluginBoundary.ps1
cargo test --locked --workspace --all-features
```

在 Windows 上，请在仓库中运行本地协议检查。需要 PowerShell 7.3 或更高版本、运行 Linux 容器的 Docker，并且需提前下载 Cargo 依赖项。Azure 和 GCS 检查还要求可通过 PATH 找到 rclone。首次运行时会下载镜像，部分测试服务器还会安装 Debian 软件包。脚本使用临时凭据，将端口发布到回环地址，并在退出时移除测试容器。

```powershell
./testing/docker/Test-Protocols.ps1
./testing/docker/Test-Protocols.ps1 -Service S3,OpenSSH
./testing/docker/Test-OpenSSH.ps1 -WithUI
```

在 Windows 上，`-WithUI` 还会通过 ConPTY 测试本地 Windows PowerShell 的历史输出滚动，并在 SSH 会话中测试同一功能。测试会等待输出 200 行带编号的文本并出现提示符，然后重放两个方向的滚轮和触控板事件，分别检查使用系统速度、50% 速度、150% 速度和重置后的可见行。实际手势的效果请另行与 Windows Terminal 比较。

S3 检查包括从磁盘经 S3 到 SFTP 的往返传输，并使用 SHA-256 验证数据。本地模拟器可用于检查协议行为。生产环境的 IAM 策略、外部证书和网络路由需要单独验证。
