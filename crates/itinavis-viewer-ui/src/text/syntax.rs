//! Detection is local to the already loaded text. Never follow Include paths,
//! inspect identities or execute a shebang to choose a presentation.
use gpui_kit::{Context, component::input::EditorState};
use itinavis::label;
use std::{path::Path, rc::Rc};

mod ssh;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Language {
    pub(super) token: &'static str,
    name: &'static str,
}

impl Language {
    pub(super) fn title(self) -> String {
        match self.token {
            "ssh_config" | "ssh_keys" => label(self.name),
            _ => self.name.to_owned(),
        }
    }

    pub(super) fn enable(self, editor: &mut EditorState, cx: &mut Context<EditorState>) {
        // GPUI uses its built-in syntect adapter unless this particular
        // read-only document needs one of the SSH grammars.
        if matches!(self.token, "ssh_config" | "ssh_keys") {
            editor.set_highlighter_factory(Rc::new(ssh::create), cx);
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
    let (token, name) = match name.as_str() {
        _ if ssh_config => ("ssh_config", "doc_ssh_config"),
        _ if ssh_key => ("ssh_keys", "doc_ssh_key"),
        ".bashrc" | ".bash_profile" | ".bash_login" | ".bash_logout" | ".bash_aliases"
        | ".profile" | ".zshrc" | ".zprofile" | ".zshenv" | ".zlogin" | ".kshrc" | "bashrc"
        | "bash.bashrc" | "profile" | "zshrc" => ("bash", "Bash"),
        "makefile" | "gnumakefile" => ("make", "Makefile"),
        "cmakelists.txt" => ("cmake", "CMake"),
        "dockerfile" | "containerfile" => ("Dockerfile", "Dockerfile"),
        ".gitconfig" | ".gitmodules" => ("gitconfig", "Git"),
        ".gitignore" => ("gitignore", "Git"),
        ".env" => ("env", ".env"),
        _ if name.starts_with(".env.") => ("env", ".env"),
        _ if file.ends_with(".C") => ("cpp", "C++"),
        _ if let Some(language) = shebang(first) => language,
        _ => match ext {
            "c" => ("c", "C"),
            "cpp" | "cc" | "cxx" | "c++" | "h" | "hpp" | "hh" | "hxx" | "ipp" | "ixx" | "inl" => {
                ("cpp", "C++")
            }
            "cs" => ("cs", "C#"),
            "go" => ("go", "Go"),
            "py" | "pyi" | "pyw" => ("python", "Python"),
            "rs" => ("rust", "Rust"),
            "java" => ("java", "Java"),
            "kt" | "kts" => ("kotlin", "Kotlin"),
            "swift" => ("swift", "Swift"),
            "scala" => ("scala", "Scala"),
            "dart" => ("dart", "Dart"),
            "rb" => ("ruby", "Ruby"),
            "php" | "phtml" => ("php", "PHP"),
            "pl" | "pm" => ("perl", "Perl"),
            "lua" => ("lua", "Lua"),
            "r" => ("r", "R"),
            "zig" => ("zig", "Zig"),
            "js" | "mjs" | "cjs" | "jsx" => ("javascript", "JavaScript"),
            "ts" | "mts" | "cts" => ("typescript", "TypeScript"),
            "tsx" => ("tsx", "TSX"),
            "vue" => ("vue", "Vue"),
            "svelte" => ("svelte", "Svelte"),
            "html" | "htm" => ("html", "HTML"),
            "css" => ("css", "CSS"),
            "scss" => ("scss", "SCSS"),
            "sass" => ("sass", "Sass"),
            "less" => ("less", "Less"),
            "sh" | "bash" | "zsh" | "ksh" => ("bash", "Bash"),
            "fish" => ("fish", "Fish"),
            "ps1" | "psm1" | "psd1" => ("powershell", "PowerShell"),
            "bat" | "cmd" => ("bat", "Batch"),
            "sql" => ("sql", "SQL"),
            "json" | "jsonc" | "jsonl" => ("json", "JSON"),
            "toml" => ("toml", "TOML"),
            "xml" | "xsl" | "xslt" | "svg" => ("xml", "XML"),
            "yml" | "yaml" => ("yaml", "YAML"),
            "md" | "mdx" | "markdown" => ("markdown", "Markdown"),
            "ini" => ("ini", "INI"),
            "diff" | "patch" => ("diff", "Diff"),
            "tf" => ("terraform", "Terraform"),
            "cmake" => ("cmake", "CMake"),
            "proto" => ("proto", "Protobuf"),
            "graphql" | "gql" => ("graphql", "GraphQL"),
            _ => return None,
        },
    };
    Some(Language { token, name })
}

fn shebang(first: &str) -> Option<(&'static str, &'static str)> {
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
            "bash" | "sh" | "zsh" | "ksh" | "dash" => ("bash", "Bash"),
            "fish" => ("fish", "Fish"),
            "python" | "pypy" => ("python", "Python"),
            "node" | "nodejs" => ("javascript", "JavaScript"),
            "pwsh" => ("powershell", "PowerShell"),
            "ruby" => ("ruby", "Ruby"),
            "perl" => ("perl", "Perl"),
            "php" => ("php", "PHP"),
            "lua" => ("lua", "Lua"),
            _ => return None,
        },
    )
}
