//! Detection is local to the already loaded text. Never follow Include paths,
//! inspect identities or execute a shebang to choose a presentation.
use gpui_kit::{Context, component::input::EditorState};
use itinavis::label;
use itinavis_viewer::{Format, Syntax, language};
use std::path::Path;

pub(super) mod search;
mod semantic;
mod ssh;
#[cfg(test)]
mod tests;

const CUSTOM: &str = "viewer_tokens";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Language {
    pub(super) token: &'static str,
}

impl Language {
    pub(super) fn for_format(format: &Format) -> Option<Self> {
        match format {
            Format::Syntax(Syntax::Language(id)) => language(id).map(|(token, _)| Self { token }),
            Format::Syntax(Syntax::Tokens { .. }) => Some(Self { token: CUSTOM }),
            _ => None,
        }
    }

    pub(super) fn title(self, format: &Format) -> String {
        match self.token {
            "ssh_config" => label("editor.syntax.ssh_config"),
            "ssh_keys" => label("editor.syntax.ssh_key"),
            CUSTOM if let Format::Syntax(Syntax::Tokens { title, .. }) = format => title.clone(),
            id => language(id).map_or(id, |(_, title)| title).to_owned(),
        }
    }

    pub(super) fn enable(
        self,
        format: &Format,
        text: &str,
        editor: &mut EditorState,
        cx: &mut Context<EditorState>,
    ) {
        // Resolve semantic offsets against the current theme whenever the editor
        // paints. Editable SSH sources recalculate these offsets on input.
        let spans = match format {
            Format::Syntax(Syntax::Tokens { tokens, .. }) => Some(
                tokens
                    .iter()
                    .map(|t| (t.range.clone(), t.kind.name()))
                    .collect(),
            ),
            _ if matches!(self.token, "ssh_config" | "ssh_keys") => {
                Some(ssh::parse(text, self.token == "ssh_keys"))
            }
            _ => None,
        };
        if let Some(spans) = spans {
            editor.set_highlighter_factory(semantic::factory(self.token, spans), cx);
        }
        editor.set_highlighter(self.token, cx);
    }
}

pub(super) fn detect(path: &Path, text: &str) -> Option<Language> {
    let path = path.to_string_lossy();
    let mut parts = path.rsplit(['/', '\\']);
    let file = parts.next()?;
    let parent = parts.next().unwrap_or_default().to_ascii_lowercase();
    let ssh_dir = parent == ".ssh";
    let name = file.to_ascii_lowercase();
    let first = text
        .trim_start_matches('\u{feff}')
        .lines()
        .next()
        .unwrap_or_default();
    let ssh_config = (ssh_dir && name == "config")
        || matches!(name.as_str(), "ssh_config" | "sshd_config")
        || matches!(parent.as_str(), "ssh_config.d" | "sshd_config.d")
        || matches!(parent.as_str(), "config.d" | "conf.d")
            && parts.next().is_some_and(|p| p.eq_ignore_ascii_case(".ssh"));
    let ssh_key = matches!(
        name.as_str(),
        "authorized_keys" | "authorized_keys2" | "known_hosts" | "known_hosts2" | "ssh_known_hosts"
    ) || ssh_dir && (name.starts_with("id_") || name.ends_with(".pub"))
        || first.starts_with("-----BEGIN ") && first.ends_with(" KEY-----")
        || first.starts_with("PuTTY-User-Key-File-")
        || first
            .split_ascii_whitespace()
            .next()
            .is_some_and(ssh::key_type);
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let token = match name.as_str() {
        _ if ssh_config => "ssh_config",
        _ if ssh_key => "ssh_keys",
        ".bashrc" | ".bash_profile" | ".bash_login" | ".bash_logout" | ".bash_aliases"
        | ".profile" | ".zshrc" | ".zprofile" | ".zshenv" | ".zlogin" | ".kshrc" | "bashrc"
        | "bash.bashrc" | "profile" | "zshrc" => "bash",
        "makefile" | "gnumakefile" => "make",
        "cmakelists.txt" => "cmake",
        // Both Dockerfile.dev and linux.Dockerfile describe builds. The adjacent
        // Dockerfile.dev.dockerignore contains ignore rules instead.
        _ if ext != "dockerignore"
            && (matches!(name.split('.').next(), Some("dockerfile" | "containerfile"))
                || matches!(ext, "dockerfile" | "containerfile")) =>
        {
            "Dockerfile"
        }
        ".gitconfig" | ".gitmodules" => "gitconfig",
        ".gitignore" => "gitignore",
        ".env" => "env",
        _ if name.starts_with(".env.") => "env",
        _ if file.ends_with(".C") => "cpp",
        _ if let Some(language) = shebang(first) => language,
        _ => match ext {
            "c" => "c",
            "cpp" | "cc" | "cxx" | "c++" | "h" | "hpp" | "hh" | "hxx" | "ipp" | "ixx" | "inl" => {
                "cpp"
            }
            "cs" => "cs",
            "go" => "go",
            "py" | "pyi" | "pyw" => "python",
            "rs" => "rust",
            "java" => "java",
            "kt" | "kts" => "kotlin",
            "swift" => "swift",
            "scala" => "scala",
            "dart" => "dart",
            "rb" => "ruby",
            "php" | "phtml" => "php",
            "pl" | "pm" => "perl",
            "lua" => "lua",
            "r" => "r",
            "zig" => "zig",
            "js" | "mjs" | "cjs" | "jsx" => "javascript",
            "ts" | "mts" | "cts" => "typescript",
            "tsx" => "tsx",
            "vue" => "vue",
            "svelte" => "svelte",
            "html" | "htm" => "html",
            "css" => "css",
            "scss" => "scss",
            "sass" => "sass",
            "less" => "less",
            "sh" | "bash" | "zsh" | "ksh" => "bash",
            "fish" => "fish",
            "ps1" | "psm1" | "psd1" => "powershell",
            "bat" | "cmd" => "bat",
            "sql" => "sql",
            "json" | "jsonc" | "jsonl" | "ndjson" | "map" => "json",
            "toml" => "toml",
            "xml" | "xsl" | "xslt" | "svg" => "xml",
            "yml" | "yaml" => "yaml",
            "md" | "mdx" | "markdown" | "mdown" | "mkd" => "markdown",
            "ini" => "ini",
            "diff" | "patch" => "diff",
            "tf" => "terraform",
            "cmake" => "cmake",
            "proto" => "proto",
            "graphql" | "gql" => "graphql",
            _ => return None,
        },
    };
    Some(Language { token })
}

fn shebang(first: &str) -> Option<&'static str> {
    let mut fields = first.strip_prefix("#!")?.split_ascii_whitespace();
    let mut executable = fields.next()?.rsplit('/').next()?;
    if executable == "env" {
        executable = fields
            .find(|f| !f.starts_with('-') && !f.contains('='))?
            .rsplit('/')
            .next()?;
    }
    Some(
        match executable.trim_end_matches(['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '.']) {
            "bash" | "sh" | "zsh" | "ksh" | "dash" => "bash",
            "fish" => "fish",
            "python" | "pypy" => "python",
            "node" | "nodejs" => "javascript",
            "pwsh" => "powershell",
            "ruby" => "ruby",
            "perl" => "perl",
            "php" => "php",
            "lua" => "lua",
            _ => return None,
        },
    )
}
