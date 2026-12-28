English | [Русский](README.ru.md) | [简体中文](README.zh.md)

# Itinavis CLI

From the repository root, build the CLI with `cargo build --locked -p itinavis-cli`. For SSH, SFTP, detailed disk usage reports and other native providers, run `uv run packaging/build.py plugins` on macOS or Linux, or `./packaging/Build-Plugins.ps1` on Windows. The libraries go in `target/debug/plugins/` beside the CLI. For a release build, use `--release` with Cargo and `uv run` or `-Release` with the Windows script.

Run `itinavis-cli --help` or `itinavis-cli sync --help` for command syntax. Operations return JSON on stdout. Help and version output are plain text. Set `--workspace DIRECTORY` or `--portable` to select the same workspace as the desktop client. On Mac, `--portable` uses `Itinavis Data` beside `Itinavis.app`. See [backing up and moving a portable profile](../../docs/USER_GUIDE.md#update-itinavis).

Run `itinavis-cli plugins` to inspect module IDs, kinds, required and optional dependencies, status and blocking IDs. A command that needs a missing module stops before it opens a connection. See the [plugin guide](../../PLUGINS.md).

## First run

```text
itinavis-cli list "Source"
itinavis-cli stat "Source/report.txt"
itinavis-cli mkdir "Target" --apply
itinavis-cli copy "Source/report.txt" "Source/data" --to "Target"
itinavis-cli copy "Source/report.txt" "Source/data" --to "Target" --apply
itinavis-cli rename "Target/report.txt" report-old.txt --apply
itinavis-cli compare Source Target --mode mirror --checksum
```

All file changes start as previews. Use `--apply` for creating a directory, copying, renaming or synchronizing without overwrites. For a move, a deletion, `chmod`, or a sync that replaces or deletes anything, inspect the entire JSON result and supply the returned `token` with `--approve TOKEN`. Never pipe tokens directly into another command. This approves a specific set of files and metadata. Use `--checksum` when comparing content matters. After changes or an interrupted transfer, compare again. A successful operation can leave earlier changes in place if a later item fails.

```text
itinavis-cli move "Source/a" "Source/b" --to Target
itinavis-cli chmod sftp://user@host/data/report.txt 640
itinavis-cli delete "Target/report-old.txt"
itinavis-cli sync Source Target --mode mirror --checksum --approve TOKEN
```

The first three lines are previews. Repeat the same command with `--approve TOKEN` after review. Deletes are permanent. `chmod` needs a provider that exposes Unix permissions. Move and copy require an existing destination directory and never overwrite a namesake.

## Analysis and recursive search

```text
itinavis-cli analyze Source Source/sub Target --depth 1 --export sizes.json
itinavis-cli search Source Target --kind file --extension txt --min-bytes 1024 --limit 50 --export matches.csv
itinavis-cli search Source --name report --path drafts/ --since 2026-01-01T00:00:00Z
```

Each root gets its own logical byte count, file and directory counts, completeness flag, skipped count and sample of errors. Counts include the root folder. Overlapping local roots reuse the same snapshot in one invocation. Do not sum overlapping roots. Results keep the specified root order, then list the largest entries first. Filters and `--depth` apply to rows. Use `--depth 0` for totals alone. Search accepts case-insensitive name and path fragments, an extension, `--kind file|folder`, inclusive byte limits and a timestamp interval from `--since` inclusive to `--before` exclusive. Supply a UTC offset or Z. Use `--cancel-file` to interrupt a scan.

The export path must be new. A `.csv` suffix selects a table, otherwise the report is JSON. Override with `--format csv` or `--format json`. CSV prefixes spreadsheet formulas with an apostrophe. An incomplete root returns code 7 while preserving the other roots in the report.

## Folder comparison

In the desktop client, put two folders side by side and choose **Compare folders** from the file menu. A is the active panel and B is the adjacent panel. Check the direction, exclusions and proposed changes. Skip an item or select A or B to resolve a conflict. After a new preview, explicitly confirm replacements and deletions. The transfer queue in Ctrl+J handles progress, pause and cancellation.

| Mode | Result |
| --- | --- |
| `push` | Add missing items on the right and update older ones. This is the default. |
| `pull` | Add missing items on the left and update older ones. |
| `both` | Copy missing and newer items in both directions. Never propagate deletions. |
| `mirror` | Make the right side match the left within the chosen scope. |
| `mirror-pull` | Make the left side match the right within the chosen scope. |

The default comparison uses size and modification time. `--tolerance 2` accepts a two-second difference. `--checksum` reads both sides for SHA-256, which can incur network charges. Use this for object stores where upload time differs from the original modification time. Equal-time edits with different content require a choice in update modes. Two-way mode has no common ancestor and picks the newer version when times differ. A file and a folder with the same name must be skipped or reconciled manually.

Use `--include "*.txt;*.md"` for file names, `--exclude "*.tmp;build"` for file and folder names, `--depth 1` for files at the root and `--hidden` to include hidden and system entries. Masks ignore case and accept `*` and `?`. Use repeated `--skip RELATIVE_PATH`, `--prefer-left RELATIVE_FILE`, or `--prefer-right RELATIVE_FILE` for individual decisions. Exclusions protect both sides. A failed listing stops comparison. Nested roots, ambiguous names and symbolic links in scope are rejected. The executor checks both listings again and copies before deleting.

## Saved jobs and scheduling

```text
itinavis-cli compare Source Target --checksum --save backup.json --at "2026-12-20T08:30[Europe/Moscow]" --repeat daily
itinavis-cli run backup.json
itinavis-cli run backup.json --due --apply
```

Keep job files outside the two roots. They contain absolute paths, masks and optional schedules. Only run trusted jobs, since a job selects which files can be sent to a remote destination. No approval token or password is stored. The destination file must be new. Omitting `--at` creates a manual job. Choose `once`, `daily`, `weekly` or `monthly` in the specified time zone. The calendar follows local clock changes and the original day of the month when possible.

In Windows Task Scheduler, create a task under the intended user account with the full executable path as the program. Set its arguments to `run "C:\Jobs\backup.json" --due --apply` and repeat every minute. On Unix an equivalent cron entry is `* * * * * /opt/itinavis/itinavis-cli run /home/user/jobs/backup.json --due --apply`. The client does not register system tasks automatically.

Only one process can run the same job file at a time. Missed runs coalesce. A successful scheduled run writes its result and next time to `backup.json.state`. A preview never advances the schedule. A dangerous change requires review. Use `run backup.json --due` and, after checking, `run backup.json --due --approve TOKEN`.

Use `run backup.json --watch --apply --cancel-file stop.txt` to watch two local folders. Events trigger a fresh comparison after a short pause. Non-destructive changes are applied once and a change requiring review stops the watcher. Results are one JSON value per line. Create the named file outside both roots to cancel. A pre-existing file prevents the job from running. The cancellation option also works without `--watch`.

## Connections

For SSH agent authentication, set `ITINAVIS_SSH_AGENT=openssh` or `ITINAVIS_SSH_AGENT=pageant` on supported platforms.

- Local paths may be relative, absolute or UNC paths on Windows.
- `sftp://user@host:22/path` needs a verified host key. Bind the credential to `ITINAVIS_SSH_TARGET=user@host:22`. Set `ITINAVIS_SSH_KEY` to the private key path and `ITINAVIS_SSH_PASSWORD` to the passphrase or login password when needed. `key FILE.pub` reads a public-key fingerprint. Use `exec sftp://user@host "pwd" --timeout 30 --apply` for an explicit server command. The server interprets the command. Output fields `stdout_base64` and `stderr_base64` preserve bytes, with an 8 MiB combined limit. On timeout, check the remote result before retrying.
- `s3://bucket/prefix` uses `AWS_PROFILE` or environment credentials and `AWS_REGION` or `AWS_DEFAULT_REGION`. Set `ITINAVIS_S3_ENDPOINT` and optionally `ITINAVIS_S3_PATH_STYLE=1` for a custom service. Anonymous reads use `ITINAVIS_S3_ANONYMOUS=1`.
- `rclone://profile/folder` reads a configured profile with the installed rclone executable.
- Read-only FTP supports `ftp://host/folder/` (unencrypted), `ftps://host/folder/` (explicit TLS), and `ftpsi://host/folder/` (implicit TLS). Access defaults to anonymous. Set `ITINAVIS_FTP_ORIGIN` to the exact scheme and authority, such as `ftps://host:21`, and supply `ITINAVIS_FTP_USER`, `ITINAVIS_FTP_PASSWORD` and optionally `ITINAVIS_FTP_ACCOUNT`. Prefer FTPS. Recursive comparisons require MLSD. LIST and NLST serve only for browsing.
- `webdav+https://host/folder/` lists a WebDAV collection. A plain HTTPS URL selects one HTTP file for `stat` or `copy`. Optional Basic credentials require a matching `ITINAVIS_DAV_ORIGIN=https://host`, `ITINAVIS_DAV_USER` and `ITINAVIS_DAV_PASSWORD`. Plain HTTP is restricted to loopback. A WebDAV collection query may retry once at the same path with a trailing slash. Other redirects are rejected. Replacements and deletions require strong entity tags. Recursive WebDAV collection deletion is disabled.
- Use the process environment or a credential manager. Keep secrets out of command lines and jobs. Run unattended tasks with a restricted account.

## Interactive SFTP

Start `itinavis-cli sftp sftp://user@host/incoming` in a terminal with the SSH settings above. The default session previews all file changes. Start with `--apply` to perform transfers, create folders and rename items. The prompt shows the remote working directory and goes to stderr. Each command returns one JSON value on stdout. Errors include the CLI code and leave the session open.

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

| Commands | Action |
| --- | --- |
| `pwd`, `cd PATH`, `ls [PATH]`, `stat PATH` | Navigate and inspect the server. |
| `lpwd`, `lcd PATH`, `lls [PATH]`, `lstat PATH` | Navigate and inspect the local computer independently. |
| `get REMOTE [LOCAL_DIR]`, `put LOCAL [REMOTE_DIR]` | Copy an item into an existing directory. Omitting the destination uses the current directory on that side. No replacements. |
| `mkdir PATH`, `lmkdir PATH` | Create one directory remotely or locally. |
| `rename PATH NEW_NAME` | Rename a remote item within its parent. |
| `rm PATH`, `chmod 640 PATH` | Preview permanent recursive deletion or a Unix permissions change. |
| `reconnect`, `quit` | Reopen the same server and directory, or leave the session. |

Use `/` for remote paths, including absolute paths, `.` and `..`. Enter names directly without URL encoding. Single or double quotes protect spaces. Single quotes preserve Windows backslashes literally. The session does not expand environment variables, wildcards or shell commands. Each input line is limited to 16 KiB.

Even with `--apply`, review the response to `rm` or `chmod` and repeat the same command with `--approve TOKEN`. A changed item requires a new preview. The current remote directory and its parents cannot be removed or renamed. A failed transfer is never replayed on reconnect.

## JSON Lines API

Start `itinavis-cli api` and send one UTF-8 JSON object per line on standard input. Each response is flushed to standard output immediately. No port or socket listener starts. Nothing loads from a profile. Example requests follow.

```jsonl
{"id":"info","method":"capabilities"}
{"id":1,"method":"stat","args":["Source/report.txt"]}
{"id":"scan","method":"compare","args":["Source","Target","--checksum"]}
{"id":2,"method":"status","target":"scan"}
{"id":3,"method":"cancel","target":"scan"}
```

Use a unique unsigned integer or a string of 1-64 ASCII letters, digits, periods, underscores or hyphens as `id`. Each argument is one string. No command interpreter expands it. A response contains the same `id`, a numeric `code` from the table below and either `result` or `error`. A malformed request can return a null ID. A partial analysis includes a result with code 7.

The worker processes operations in order. The three control methods can reply ahead of earlier requests. `status` and `cancel` accept only an active or queued ID as `target`. Wait for the original request's final response after cancellation. A finished request returns code 4 to a later control call. Cancellation takes effect at an operation checkpoint. Already committed changes remain. Closing stdin drains accepted work. A well-formed stream exits with code 0 even if individual requests fail.

Supported operations are `list`, `stat`, `search`, `analyze`, `compare`, `sync`, `mkdir`, `copy`, `move`, `rename`, `delete` and `chmod`. The process defaults to local reads and previews. Only the launching process can enable more permissions.

- `--allow-remote` enables remote addresses and network shares.
- `--allow-write` permits requests with `--apply`. The same safety checks as in the CLI still apply.
- `--allow-write --allow-reviewed` permits `--approve TOKEN`. A matching preview token is still required.

Requests cannot switch workspaces, export files, save or run jobs, execute shell commands or start nested API sessions. These checks do not isolate the process from files accessible to the current account. Use trusted callers and a restricted account.

For a batch, explicitly run `itinavis-cli api --file trusted.jsonl`. A script is a sequence of the same operations. The client checks the entire file's request structure, options, IDs and permissions before the first operation. It stops at the first runtime error and returns that code. `status` and `cancel` require stdin. Use `--cancel-file stop.txt` to interrupt a batch. Review the file before granting writes, especially with network access.

Limits are 64 KiB per request, 64 arguments, 8 MiB per reply, 5,000 rows, 32 pending operations and 4,096 requests per stream. Search and analysis default to 1,000 rows per root. Set `--limit` to keep their combined row limit within 5,000. Files are limited to 4 MiB and 128 calls. An oversized input line terminates the stream. Large result sets should be split across requests or exported using the regular CLI.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success, preview or job not due |
| 1 | Other I/O or unsupported operation |
| 2 | Invalid arguments, invalid job, missing or stale approval |
| 3 | Permission, host verification or login failure |
| 4 | Missing item |
| 5 | Conflict or invalid listing |
| 6 | Interrupted operation or connection |
| 7 | Execution stopped while processing a batch. Read the completed count. |
| 8 | Job locked |
| 9 | Nonzero SSH command status. See `status` for the server code. |
