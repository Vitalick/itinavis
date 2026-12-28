[English](README.md) | [Русский](README.ru.md) | 简体中文

# Itinavis 查看器 SDK

`viewer` 可以显示生成的文本、添加格式化视图，或高亮显示原始源码。请根据文件格式选择能满足需求的最简单方案。

| 目标 | API | 协议 |
| --- | --- | --- |
| 将扩展名映射到内置语言 | 清单中的 `syntax` | 无需可执行文件 |
| 生成纯文本预览 | `run` | `itinavis-viewer-v1` |
| 显示关联到源文件行号的内容块 | `run_blocks` | `itinavis-viewer-v2` |
| 根据源文件选择语言或返回语义标记 | `run_syntax` | `itinavis-viewer-v3` |

## 无需运行代码即可映射扩展名

在应用程序所在目录创建 `plugins/python-sample/plugin.json`，然后重启 Itinavis。

```json
{
  "api": 1,
  "id": "python-sample",
  "kind": "viewer",
  "name": { "en": "Python samples", "ru": "Примеры Python", "zh": "Python 示例" },
  "description": { "en": "Highlight Python sample files.", "ru": "Подсветка кода в примерах Python.", "zh": "高亮显示 Python 示例文件。" },
  "extensions": ["pysample", "pyexample"],
  "syntax": "python"
}
```

用 Ctrl+Q 或 F3 打开 `demo.pysample`。源码编辑器将使用 Python 语法，并保留原有的高亮开关。此清单无需可执行文件，也不会向「工具」菜单添加命令。在插件设置中禁用它即可恢复自动检测。扩展名不区分大小写，开头不带点。按插件目录顺序找到的第一个已启用且匹配的别名优先于自动检测结果。

[语言表](src/languages.rs)列出了所有 ID，包括 `cpp`、`go`、`python`、`bash`、`ssh_config` 和 `ssh_keys`。可使用 `language(id)` 检查标识符。未知的名称和未指定扩展名的别名会被拒绝。

## 试用自定义语法高亮器

在工作区根目录构建 [Flow 示例](examples/flow-syntax.rs)。

```sh
cargo build -p itinavis-viewer-sdk --example flow-syntax
```

1. 在安装应用程序的目录下创建 `plugins/flow-syntax/`。
2. 将[示例清单](examples/plugin.json)复制到该目录并命名为 `plugin.json`，再将 `target/debug/examples/flow-syntax` 中的可执行文件复制到同一目录。Windows 下保留 `.exe` 扩展名，Unix 下保留执行权限。
3. 重启 Itinavis。选中一个 `.flow` 文件并选择**工具 > Flow**，也可以在启用外部查看器后按 F3。`viewers.conf` 中显式指定的关联优先于可执行程序清单。

可在 `demo.flow` 中试用以下内容。

```text
step collect
wait 42 # milliseconds
end
```

示例会标记关键字、数字、布尔值和注释。如果文件第一行是 `# python`，则使用内置的 Python 语法。用户仍可在编辑器中选择、搜索和复制源文本。颜色取自当前主题。

可执行程序清单指定了 `"adapter": "syntax"` 和 `"program": "flow-syntax"`。可添加 `"syntax": "python"`，为自动预览设置默认语言。按 Ctrl+Q 或移动光标不会运行辅助程序。辅助程序以当前账户权限运行，请仅安装可信程序。参见[安装插件](../../PLUGINS.zh.md)。

如要在 `viewers.conf` 中显式关联 v3 程序，可添加如下所示的一行。

```text
flow=itinavis-viewer-v3|plugins/flow-syntax/flow-syntax
```

## 源文本与响应格式

`run_syntax(|source: &str, truncated: bool| ...)` 最多接收文件开头的 16 KiB。它会去掉开头的 UTF-8 BOM 和截断处不完整的末尾字符。CRLF 和制表符按原始字节计算。无效的 UTF-8 以及 CR、LF、制表符以外的控制字符会被拒绝。

返回 `Syntax::Language("rust".into())` 或 `Syntax::Tokens { title, tokens }`。每个 `Token` 都应指定输入字符串中的 UTF-8 字节范围 `range`（左闭右开）及 `TokenKind`。范围必须非空、按序排列、互不重叠，且与字符边界对齐。跳过无需设置样式的文本。最多接受 2,048 个标记，标题必须为非空白单行，长度不超过 64 个 UTF-8 字节。加载更多文本后，编辑器可以按指定语言重新解析内容。自定义标记仅适用于生成这些标记时预览的文件前缀。

非 Rust 辅助程序接收三个参数，依次为协议、临时文件的绝对路径和 `complete` 或 `truncated`。将 UTF-8 文本写入标准输出，换行使用 LF 或 CRLF。诊断信息写入标准错误。v3 响应只包含元数据。字段之间用实际的制表符分隔。

```text
itinavis-viewer-v3
language	python
```

对于文本 `wait 42`，标记响应如下。

```text
itinavis-viewer-v3
tokens	Flow
keyword	0	4
number	5	7
```

支持的角色有 `attribute`、`boolean`、`comment`、`constant`、`function`、`keyword`、`number`、`operator`、`property`、`punctuation`、`string`、`type`、`variable`。查看器会对照自己的源文件字节验证响应。完整响应的大小上限为 64 KiB。如果辅助程序运行失败、响应无效或等待超过五秒，将回退到内置预览。

## 测试

```sh
cargo test -p itinavis-viewer-sdk --all-targets
cargo test -p itinavis-viewer --test syntax
cargo test -p itinavis-viewer-ui --lib syntax
```

集成测试会启动独立进程，按真实的 v3 辅助程序进行调用。测试涵盖 Unicode、CRLF、截断、指定语言以及拒绝越界标记。
