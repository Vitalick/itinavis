[English](README.md) | [Русский](README.ru.md) | 简体中文

# Itinavis 命令行工具（CLI）

在仓库根目录运行 `cargo build --locked -p itinavis-cli` 构建命令行工具。如需 SSH、SFTP、详细的磁盘使用情况报告和其他原生提供程序，请在 macOS 或 Linux 上运行 `uv run packaging/build.py plugins`，在 Windows 上运行 `./packaging/Build-Plugins.ps1`。生成的库位于命令行工具旁的 `target/debug/plugins/` 目录中。构建发布版本时，请将 `--release` 参数添加到 Cargo 和 `uv run` 命令中，或为 Windows 脚本添加 `-Release` 参数。

运行 `itinavis-cli --help` 或 `itinavis-cli sync --help` 查看命令语法。操作结果以 JSON 格式写入标准输出。帮助和版本信息以纯文本显示。使用 `--workspace DIRECTORY` 或 `--portable` 可选择与桌面客户端相同的工作区。在 Mac 上，`--portable` 使用 `Itinavis Data` 目录，该目录与 `Itinavis.app` 同级。请参阅[备份和迁移便携版配置](../../docs/USER_GUIDE.zh.md#更新-itinavis)。

运行 `itinavis-cli plugins` 可查看模块 ID、类型、必需和可选依赖项、状态，以及阻止其加载的模块 ID。如果命令所需的模块缺失，命令会在建立连接前停止。请参阅[插件指南](../../PLUGINS.zh.md)。

## 首次运行

```text
itinavis-cli list "Source"
itinavis-cli stat "Source/report.txt"
itinavis-cli mkdir "Target" --apply
itinavis-cli copy "Source/report.txt" "Source/data" --to "Target"
itinavis-cli copy "Source/report.txt" "Source/data" --to "Target" --apply
itinavis-cli rename "Target/report.txt" report-old.txt --apply
itinavis-cli compare Source Target --mode mirror --checksum
```

所有文件更改都会先显示预览。创建目录、复制、重命名或执行无需覆盖的同步时，使用 `--apply` 应用更改。对于移动、删除、`chmod` 或涉及替换或删除的同步，请仔细检查完整的 JSON 结果，再将返回的 `token` 通过 `--approve TOKEN` 传入。切勿通过管道将令牌直接传给另一条命令。令牌仅批准对特定的一组文件和元数据进行操作。需要比较内容时，请使用 `--checksum`。文件发生更改或传输中断后，请重新比较。如果后续项目处理失败，此前成功执行的更改可能仍会保留。

```text
itinavis-cli move "Source/a" "Source/b" --to Target
itinavis-cli chmod sftp://user@host/data/report.txt 640
itinavis-cli delete "Target/report-old.txt"
itinavis-cli sync Source Target --mode mirror --checksum --approve TOKEN
```

前三行命令只生成预览。核对后，在原命令后加上 `--approve TOKEN` 再次运行。删除是永久性的。`chmod` 需要提供程序支持 Unix 权限。移动和复制都要求目标目录已存在，且不会覆盖同名项目。

## 分析和递归搜索

```text
itinavis-cli analyze Source Source/sub Target --depth 1 --export sizes.json
itinavis-cli search Source Target --kind file --extension txt --min-bytes 1024 --limit 50 --export matches.csv
itinavis-cli search Source --name report --path drafts/ --since 2026-01-01T00:00:00Z
```

每个根目录都单独统计逻辑字节数、文件数和目录数，并附有完整性标志、跳过数量和部分错误示例。统计包含根目录本身。一次调用中，范围重叠的本地根目录会复用同一快照。请勿将重叠根目录的统计结果相加。结果保留指定的根目录顺序，每个根目录下按项目大小降序排列。筛选条件和 `--depth` 适用于结果行。使用 `--depth 0` 可仅查看汇总。搜索支持不区分大小写的名称和路径片段、扩展名、`--kind file|folder`、包含边界值的字节数范围，以及从 `--since`（含）到 `--before`（不含）的时间戳区间。时间戳须包含 UTC 偏移量或 Z。使用 `--cancel-file` 可中断扫描。

导出路径必须指向尚不存在的文件。使用 `.csv` 后缀时导出表格，其他情况下导出 JSON 报告。可以用 `--format csv` 或 `--format json` 明确指定格式。导出 CSV 时，会在电子表格公式前加上单引号。如果某个根目录的结果不完整，退出码为 7，报告仍会保留其他根目录的结果。

## 比较文件夹

在桌面客户端中并排打开两个文件夹，从文件菜单中选择**比较文件夹**。A 是当前窗格，B 是相邻窗格。请核对方向、排除项和拟执行的更改。要解决冲突，可以跳过该项，或选择 A 或 B。重新预览后，请手动确认替换和删除操作。按 Ctrl+J 可在传输队列中查看进度、暂停或取消操作。

| 模式 | 结果 |
| --- | --- |
| `push` | 在右侧补齐缺少的项目并更新较旧的项目。这是默认模式。 |
| `pull` | 在左侧补齐缺少的项目并更新较旧的项目。 |
| `both` | 双向复制缺少的项目和较新的项目。不会将一侧的删除操作同步到另一侧。 |
| `mirror` | 在所选范围内使右侧与左侧一致。 |
| `mirror-pull` | 在所选范围内使左侧与右侧一致。 |

默认按大小和修改时间进行比较。`--tolerance 2` 允许两秒的时间差。`--checksum` 会读取两侧的内容以计算 SHA-256，可能产生网络费用。对于上传时间与原始修改时间不同的对象存储，可使用此选项。在更新模式下，修改时间相同但内容不同的文件需要手动选择。双向模式没有共同的基准版本，时间不同时会选用较新的版本。当文件与文件夹同名时，必须跳过该项或手动解决冲突。

使用 `--include "*.txt;*.md"` 匹配文件名，使用 `--exclude "*.tmp;build"` 排除匹配的文件名和文件夹名，使用 `--depth 1` 将范围限制为根目录下的文件，使用 `--hidden` 包含隐藏项目和系统项目。掩码不区分大小写，支持 `*` 和 `?`。可以重复指定 `--skip RELATIVE_PATH`、`--prefer-left RELATIVE_FILE` 或 `--prefer-right RELATIVE_FILE`，逐项决定如何处理。排除规则同时保护两侧。如果无法列出目录内容，比较就会停止。若根目录相互嵌套，或范围内有歧义名称或符号链接，操作会被拒绝。执行前会再次检查两侧的目录列表，先复制，再删除。

## 保存任务和安排运行时间

```text
itinavis-cli compare Source Target --checksum --save backup.json --at "2026-12-20T08:30[Europe/Moscow]" --repeat daily
itinavis-cli run backup.json
itinavis-cli run backup.json --due --apply
```

请将任务文件保存在两个根目录之外。任务文件包含绝对路径、掩码和可选的运行计划。任务可指定哪些文件会发送到远程目标，因此请仅运行受信任的任务。文件中不会保存批准令牌或密码。保存任务时必须使用尚不存在的文件。省略 `--at` 会创建手动运行的任务。可在指定时区选择 `once`、`daily`、`weekly` 或 `monthly`。计划会随当地时钟的变化进行调整，并尽可能保持每月的原定日期。

在 Windows 任务计划程序中，以预定的用户账号创建任务，将程序设为可执行文件的完整路径。将参数设为 `run "C:\Jobs\backup.json" --due --apply`，并设置为每分钟重复一次。在 Unix 上，等效的 cron 条目为 `* * * * * /opt/itinavis/itinavis-cli run /home/user/jobs/backup.json --due --apply`。客户端不会自动注册系统任务。

同一任务文件同一时间只能由一个进程执行。错过多次运行时会合并执行一次。计划任务成功运行后，会将结果和下次运行时间写入 `backup.json.state`。预览不会推进运行计划。涉及风险的更改需要审核。请先使用 `run backup.json --due`，核对后再运行 `run backup.json --due --approve TOKEN`。

使用 `run backup.json --watch --apply --cancel-file stop.txt` 可监视两个本地文件夹。检测到事件后，程序会稍等片刻再重新比较。程序会应用一次非破坏性更改，遇到需要审核的更改时则会停止监视。结果每行输出一个 JSON 值。要取消监视，请在两个根目录之外创建指定的文件。如果该文件已存在，任务将不会运行。即使没有使用 `--watch`，也可以使用此取消选项。

## 连接

在支持的平台上，将环境变量设为 `ITINAVIS_SSH_AGENT=openssh` 或 `ITINAVIS_SSH_AGENT=pageant` 即可使用 SSH 代理进行身份验证。

- 本地路径可以是相对路径或绝对路径，在 Windows 上还可以使用 UNC 路径。
- `sftp://user@host:22/path` 需要已验证的主机密钥。通过 `ITINAVIS_SSH_TARGET=user@host:22` 将凭据绑定到目标。将 `ITINAVIS_SSH_KEY` 设为私钥路径，必要时将 `ITINAVIS_SSH_PASSWORD` 设为密钥口令或登录密码。`key FILE.pub` 可读取公钥指纹。使用 `exec sftp://user@host "pwd" --timeout 30 --apply` 可明确指定要在服务器上运行的命令。命令由服务器解释。输出字段 `stdout_base64` 和 `stderr_base64` 保留原始字节，合计上限为 8 MiB。如果超时，请先检查远程执行结果再重试。
- `s3://bucket/prefix` 使用 `AWS_PROFILE` 或环境变量提供的凭据，并通过 `AWS_REGION` 或 `AWS_DEFAULT_REGION` 获取区域。对于自定义服务，请设置 `ITINAVIS_S3_ENDPOINT`，并按需设置 `ITINAVIS_S3_PATH_STYLE=1`。匿名读取时使用 `ITINAVIS_S3_ANONYMOUS=1`。
- `rclone://profile/folder` 通过已安装的 rclone 可执行文件读取现有配置。
- 只读 FTP 支持 `ftp://host/folder/`（未加密）、`ftps://host/folder/`（显式 TLS）和 `ftpsi://host/folder/`（隐式 TLS）。默认使用匿名访问。将 `ITINAVIS_FTP_ORIGIN` 设为完全匹配的协议、主机和端口，例如 `ftps://host:21`，并提供 `ITINAVIS_FTP_USER`、`ITINAVIS_FTP_PASSWORD` 和可选的 `ITINAVIS_FTP_ACCOUNT`。建议优先使用 FTPS。递归比较需要 MLSD 支持。LIST 和 NLST 仅用于浏览。
- `webdav+https://host/folder/` 用于列出 WebDAV 集合中的内容。普通 HTTPS 地址会为 `stat` 或 `copy` 指定单个 HTTP 文件。使用可选的 Basic 身份验证时，需要设置与目标匹配的 `ITINAVIS_DAV_ORIGIN=https://host`、`ITINAVIS_DAV_USER` 和 `ITINAVIS_DAV_PASSWORD`。明文 HTTP 仅限环回地址。查询 WebDAV 集合时，可在同一路径末尾加上斜杠重试一次。其他重定向会被拒绝。替换和删除需要强实体标签。WebDAV 集合的递归删除已禁用。
- 使用进程环境变量或凭据管理器。请勿在命令行和任务文件中包含机密信息。请使用权限受限的账号运行无人值守任务。

## 交互式 SFTP

在已按上述方式配置 SSH 的终端中运行 `itinavis-cli sftp sftp://user@host/incoming`。默认情况下，会话只预览所有文件更改。启动时加上 `--apply` 可执行传输、创建文件夹和重命名项目。提示符显示远程工作目录，并写入标准错误。每条命令在标准输出中返回一个 JSON 值。错误信息包含命令行工具的错误码，会话仍然保持打开。

```text
help
pwd
ls
lcd 'C:\Users\Me\Downloads'
get "monthly report.csv"
cd ../outgoing
put 'new report.csv'
help chmod
quit
```

| 命令 | 操作 |
| --- | --- |
| `pwd`、`cd PATH`、`ls [PATH]`、`stat PATH` | 在服务器上切换目录并查看项目信息。 |
| `lpwd`、`lcd PATH`、`lls [PATH]`、`lstat PATH` | 单独在本地计算机上切换目录并查看项目信息。 |
| `get REMOTE [LOCAL_DIR]`、`put LOCAL [REMOTE_DIR]` | 将项目复制到已存在的目录中。省略目标目录时，使用目标端的当前目录。不会替换现有项目。 |
| `mkdir PATH`、`lmkdir PATH` | 在远程或本地创建一个目录。 |
| `rename PATH NEW_NAME` | 在远程项目所在的目录中为其重命名。 |
| `rm PATH`、`chmod 640 PATH` | 预览递归永久删除操作或 Unix 权限更改。 |
| `reconnect`、`quit` | 重新打开同一服务器和目录，或退出会话。 |

远程路径使用 `/` 作为分隔符，支持绝对路径、`.` 和 `..`。直接输入名称，无需进行 URL 编码。包含空格的名称可用单引号或双引号括起来。单引号会原样保留 Windows 路径中的反斜杠。会话不会展开环境变量、通配符或 Shell 命令。每行输入上限为 16 KiB。

即使使用了 `--apply`，也要先检查 `rm` 或 `chmod` 的响应，再在原命令后加上 `--approve TOKEN` 重新执行。如果项目已发生变化，需要重新预览。不能删除或重命名当前远程目录及其任何上级目录。重新连接时不会自动重试失败的传输。

## JSON Lines API

启动 `itinavis-cli api`，通过标准输入发送 UTF-8 编码的 JSON 对象，每行一个。每条响应都会立即写入标准输出并刷新缓冲区。进程不会监听任何端口或套接字，也不会从配置中加载任何内容。以下是请求示例。

```jsonl
{"id":"info","method":"capabilities"}
{"id":1,"method":"stat","args":["Source/report.txt"]}
{"id":"scan","method":"compare","args":["Source","Target","--checksum"]}
{"id":2,"method":"status","target":"scan"}
{"id":3,"method":"cancel","target":"scan"}
```

每个 `id` 必须唯一，可使用无符号整数，或由 1 至 64 个 ASCII 字母、数字、英文句点、下划线或连字符组成的字符串。每个参数都是一个字符串，不会经过命令解释器展开。响应中包含相同的 `id`、下表中的数字 `code`，以及 `result` 或 `error`。格式错误的请求可能返回值为 null 的 ID。如果分析只完成了一部分，响应会包含已取得的结果和代码 7。

工作线程按顺序处理操作。三种控制方法可以先于更早提交的请求返回响应。`status` 和 `cancel` 的 `target` 仅接受正在执行或排队中的请求 ID。取消后，请等待原请求的最终响应。如果请求已经完成，之后对它发起的控制调用会返回代码 4。取消会在操作的检查点生效。已提交的更改仍会保留。关闭标准输入后，进程会处理完已接受的任务。只要输入流格式正确，即使个别请求失败，进程也会以退出码 0 结束。

支持的操作有 `list`、`stat`、`search`、`analyze`、`compare`、`sync`、`mkdir`、`copy`、`move`、`rename`、`delete` 和 `chmod`。默认情况下，进程仅允许本地读取和预览。只有启动它的进程可以授予更多权限。

- `--allow-remote` 允许使用远程地址和网络共享。
- `--allow-write` 允许请求使用 `--apply`。命令行工具的安全检查仍然适用。
- `--allow-write --allow-reviewed` 允许使用 `--approve TOKEN`。仍需提供与预览匹配的令牌。

请求不能切换工作区、导出文件、保存或运行任务、执行 Shell 命令，也不能启动嵌套的 API 会话。这些检查无法阻止进程访问当前账号有权访问的文件。请仅允许受信任的程序调用 API，并使用权限受限的账号。

要进行批处理，请直接运行 `itinavis-cli api --file trusted.jsonl`。脚本由上述操作依次组成。执行第一项操作前，客户端会检查整个文件的请求结构、选项、ID 和权限。遇到第一个运行时错误时，客户端会停止并返回相应的错误码。`status` 和 `cancel` 需要使用标准输入。可用 `--cancel-file stop.txt` 中断批处理。授予写入权限前请检查文件，尤其是在允许网络访问的情况下。

每条请求最多 64 KiB，最多包含 64 个参数。每条响应最多 8 MiB、5,000 行。待处理的操作最多 32 项，每个输入流最多包含 4,096 条请求。搜索和分析默认每个根目录最多返回 1,000 行。请设置 `--limit`，使各根目录的行数上限合计不超过 5,000。批处理文件不得超过 4 MiB，且最多包含 128 次调用。单行输入超出大小限制时，输入流会终止。结果集过大时，请拆分为多次请求，或通过常规命令行工具导出。

## 退出码

| 代码 | 含义 |
| --- | --- |
| 0 | 操作成功、仅预览或任务尚未到运行时间 |
| 1 | 其他 I/O 错误或不支持的操作 |
| 2 | 参数无效、任务无效、缺少批准或批准已失效 |
| 3 | 权限不足、主机验证失败或登录失败 |
| 4 | 项目不存在 |
| 5 | 发生冲突或目录列表无效 |
| 6 | 操作或连接中断 |
| 7 | 批处理执行中止。请查看已完成数量。 |
| 8 | 任务已锁定 |
| 9 | SSH 命令返回非零状态。请查看 `status` 获取服务器返回的状态码。 |
