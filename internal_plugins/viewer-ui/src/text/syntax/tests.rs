use super::detect;
use crate::{Content, PreviewPane};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_viewer::{Format, Syntax, Token, TokenKind};
use std::{path::Path, sync::Arc};

#[test]
fn language_follows_names_paths_and_interpreters() {
    for (path, first, token) in [
        ("main.go", "", "go"),
        ("test.PY", "", "python"),
        ("util.hpp", "", "cpp"),
        ("styles.scss", "", "scss"),
        ("styles.css", "", "css"),
        ("Dockerfile", "FROM scratch", "Dockerfile"),
        ("packaging/linux.Dockerfile", "FROM rust", "Dockerfile"),
        (r"C:\src\Dockerfile.dev", "FROM alpine", "Dockerfile"),
        ("Containerfile", "", "Dockerfile"),
        ("containerfile.test", "", "Dockerfile"),
        ("build.CONTAINERFILE", "", "Dockerfile"),
        ("docker-compose.yml", "services:", "yaml"),
        ("deploy.ps1", "", "powershell"),
        ("/home/test/.bashrc", "", "bash"),
        ("deploy", "#!/usr/bin/env bash", "bash"),
        ("run", "#!/usr/bin/env -S python3.13 -u", "python"),
        (r"C:\Users\demo\.ssh\config", "Host demo", "ssh_config"),
        ("~/.ssh/config.d/demo", "", "ssh_config"),
        ("/etc/ssh/sshd_config.d/default.conf", "", "ssh_config"),
        ("known_hosts", "", "ssh_keys"),
        ("~/.ssh/id_ed25519.pub", "", "ssh_keys"),
        ("test", "-----BEGIN OPENSSH PRIVATE KEY-----", "ssh_keys"),
        ("sample.pub", "ssh-ed25519 AAAA test", "ssh_keys"),
    ] {
        assert_eq!(
            detect(Path::new(path), first).unwrap().token,
            token,
            "{path}"
        );
    }
    for path in [
        "config",
        ".ssh/notes.txt",
        "unknown",
        "a.pub",
        ".git/config",
        ".dockerignore",
        "Dockerfile.dev.dockerignore",
        "Dockerfiles",
    ] {
        assert!(detect(Path::new(path), "text").is_none());
    }
}

#[gpui_kit::test]
async fn source_editor_uses_the_bundled_grammars_and_keeps_its_selection(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, |_, cx| {
                cx.new(|_| PreviewPane::new(Arc::default()))
            })
        })
        .await
        .unwrap();
    for (file, token, code) in [
        ("demo.cpp", "cpp", "int main() {\n    return 0;\n}\n"),
        ("demo.go", "go", "func main() {\n    println(42)\n}\n"),
        ("demo.py", "python", "data = {\n    'sample': 42,\n}\n"),
        (".bashrc", "bash", "hello() {\n    echo test\n}\n"),
        ("style.scss", "scss", "body {\n    color: blue;\n}\n"),
        ("style.css", "css", "body {\n    color: blue;\n}\n"),
        (
            "linux.Dockerfile",
            "Dockerfile",
            "FROM alpine\nRUN <<EOF\nhello() {\n  echo hello\n}\nhello\nEOF\n",
        ),
        ("~/.ssh/config", "ssh_config", "Host test\n   Port 22\n"),
        ("authorized_keys", "ssh_keys", "ssh-ed25519 AAAA test\n"),
        (
            "named.flow",
            "python",
            "data = {\r\n    'sample': 42,\r\n}\r\n",
        ),
        ("custom.flow", super::CUSTOM, "step тест 42\r\n"),
    ] {
        pane.update(cx, |pane, cx| {
            pane.discard(cx);
            pane.file = Some(Location {
                source: Arc::new(LocalFiles),
                path: file.into(),
            });
            let format = match file {
                "named.flow" => Format::Syntax(Syntax::Language("python".into())),
                "custom.flow" => Format::Syntax(Syntax::Tokens {
                    title: "Flow".into(),
                    tokens: vec![Token {
                        range: 0..4,
                        kind: TokenKind::Keyword,
                    }],
                }),
                _ => Format::Text,
            };
            pane.content = Content::Ready {
                format,
                body: code.into(),
                truncated: false,
                fallback: false,
                document: None,
            };
            cx.notify();
        });
        cx.run_until_parked();
        for enabled in [true, false, true] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let editor = pane.read(cx).text.editor.clone().unwrap();
                let state = editor.read(cx);
                assert_eq!(
                    state.language_name().as_ref(),
                    if enabled { token } else { "text" }
                );
                assert_eq!(state.value().as_ref(), code);
                if enabled && !token.starts_with("ssh_") && token != super::CUSTOM {
                    // Syntect only supplies brace folds when the named syntax
                    // actually exists and the editor ran its adapter.
                    assert!(!state.fold_candidates().is_empty(), "{file}");
                }
                if !enabled {
                    assert_eq!(state.cursor(), 3);
                }
                editor.update(cx, |state, cx| {
                    state.set_selected_range_with_direction(1..3, false, cx)
                });
                win.click("preview-highlight", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
    }
}
