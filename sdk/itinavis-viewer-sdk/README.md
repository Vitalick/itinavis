English | [Русский](README.ru.md) | [简体中文](README.zh.md)

# Itinavis viewer SDK

A `viewer` can display generated text, add a formatted view or highlight the original source. Choose the simplest option that covers your file format.

| Goal | API | Protocol |
| --- | --- | --- |
| Map extensions to a built-in language | `syntax` in the manifest | No executable |
| Generate a plain text preview | `run` | `itinavis-viewer-v1` |
| Show blocks linked to source lines | `run_blocks` | `itinavis-viewer-v2` |
| Choose a language from the source or return semantic tokens | `run_syntax` | `itinavis-viewer-v3` |

## Map an extension without running code

Create `plugins/python-sample/plugin.json` beside the application, then restart Itinavis.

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

Open `demo.pysample` with Ctrl+Q or F3. The source editor uses the Python grammar, including its usual highlighting toggle. This manifest needs no executable and adds no command to Tools. Disable it in plugin settings to restore automatic detection. Extensions are case-insensitive, without a leading dot. The first matching enabled alias in plugin directory order takes priority over automatic detection.

The [language table](src/languages.rs) lists all IDs, including `cpp`, `go`, `python`, `bash`, `ssh_config` and `ssh_keys`. Use `language(id)` to check a token. Unknown names and aliases without extensions are rejected.

## Try a custom highlighter

Build the [Flow example](examples/flow-syntax.rs) from the workspace root.

```sh
cargo build -p itinavis-viewer-sdk --example flow-syntax
```

1. Create `plugins/flow-syntax/` next to the installed application.
2. Copy the [example manifest](examples/plugin.json) as `plugin.json` and the executable from `target/debug/examples/flow-syntax` into that directory. Keep the `.exe` suffix on Windows and executable permissions on Unix.
3. Restart Itinavis. Select a `.flow` file and choose **Tools > Flow**, or use F3 with external viewers enabled. Explicit associations in `viewers.conf` take priority over executable manifests.

Try these contents in `demo.flow`.

```text
step collect
wait 42 # milliseconds
end
```

The example marks keywords, numbers, booleans and comments. A file starting with the line `# python` selects the built-in Python grammar instead. The editor keeps the source available for selection, search and copying. The active theme supplies the colors.

The executable manifest specifies `"adapter": "syntax"` and `"program": "flow-syntax"`. You can add `"syntax": "python"` to provide a default language for automatic previews. Ctrl+Q and cursor movement never run a helper. Only install trusted programs. They run with your account's permissions. See [plugin installation](../../PLUGINS.md).

For an explicit v3 association in `viewers.conf`, use one line like the following.

```text
flow=itinavis-viewer-v3|plugins/flow-syntax/flow-syntax
```

## Source and response contract

`run_syntax(|source: &str, truncated: bool| ...)` receives at most the first 16 KiB. It removes an initial UTF-8 BOM and an incomplete final character at a truncated boundary. CRLF and tabs count as their original bytes. Invalid UTF-8 and control characters other than CR, LF and tab are rejected.

Return `Syntax::Language("rust".into())` or `Syntax::Tokens { title, tokens }`. For each `Token`, use a half-open UTF-8 byte `range` in the supplied string and a `TokenKind`. Ranges must be nonempty, ordered, disjoint and aligned to character boundaries. Leave unstyled text out. At most 2,048 tokens and a nonblank single-line title of at most 64 UTF-8 bytes are accepted. When the user loads more text, the editor can reparse a named language. Tokens only apply to the exact preview prefix.

For non-Rust helpers the three arguments are the protocol, an absolute temporary file path and `complete` or `truncated`. Write UTF-8 to stdout, with LF or CRLF line endings. Write diagnostics to stderr. A v3 response contains only metadata. Separate fields with literal tabs.

```text
itinavis-viewer-v3
language	python
```

For the text `wait 42` a token response looks like this.

```text
itinavis-viewer-v3
tokens	Flow
keyword	0	4
number	5	7
```

Supported roles are `attribute`, `boolean`, `comment`, `constant`, `function`, `keyword`, `number`, `operator`, `property`, `punctuation`, `string`, `type`, `variable`. The viewer checks the response against its own source bytes. The entire response is limited to 64 KiB. A failed helper, an invalid reply or a timeout after five seconds falls back to the built-in preview.

## Tests

```sh
cargo test -p itinavis-viewer-sdk --all-targets
cargo test -p itinavis-viewer --test syntax
cargo test -p itinavis-viewer-ui --lib syntax
```

The integration test launches a separate process as a real v3 helper. It checks Unicode, CRLF, truncation, named languages and rejection of out-of-range tokens.
