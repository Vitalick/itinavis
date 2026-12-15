//! Read the dependency declarations for the settings screen even when a
//! provider is absent. Only Build-Plugins stages binaries beside the host.
use std::{env, fs, path::PathBuf};

#[allow(dead_code)]
#[path = "../../sdk/native/plugin.rs"]
mod sdk;

fn main() {
    let source = PathBuf::from("../../plugins");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut catalog =
        String::from("fn bundled_dependencies(id: Plugin) -> (u64, u64) { match id {\n");
    let mut capabilities =
        String::from("fn bundled_kinds(id: Plugin) -> Vec<String> { match id {\n");
    for plugin in sdk::Plugin::ALL {
        let path = source.join(format!("{}-plugin/register.rs", plugin.id()));
        if !path.is_file() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", path.display());
        let definition = fs::read_to_string(&path).unwrap();
        let body = definition
            .split_once("register!")
            .unwrap()
            .1
            .split_once('{')
            .unwrap()
            .1;
        let slot = body.split_once(',').unwrap().0.trim();
        // Keep only the capability IDs for the offline catalog. Localized
        // names, descriptions and settings come from the installed library.
        if plugin.kind() == "multi" {
            let manifest = path.with_file_name("metadata.json");
            println!("cargo:rerun-if-changed={}", manifest.display());
            let metadata: serde_json::Value =
                serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
            let kinds: Vec<String> = serde_json::from_value(metadata["kinds"].clone()).unwrap();
            assert!(kinds.len() >= 2, "{slot} must declare its capabilities");
            capabilities.push_str(&format!(
                "Plugin::{slot} => {kinds:?}.into_iter().map(String::from).collect(),\n"
            ));
        }
        let edges = |field: &str| {
            let list = body
                .split_once(field)
                .unwrap()
                .1
                .split_once('[')
                .unwrap()
                .1
                .split_once(']')
                .unwrap()
                .0;
            list.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| format!("Plugin::{s}.bit()"))
                .reduce(|all, item| format!("{all} | {item}"))
                .unwrap_or_else(|| "0".to_owned())
        };
        catalog.push_str(&format!(
            "Plugin::{slot} => ({}, {}),\n",
            edges("requires:"),
            edges("optional:")
        ));
    }
    catalog.push_str("
        Plugin::LocalTerminal | Plugin::Telnet | Plugin::Serial | Plugin::Raw => (Plugin::Terminal.bit(), 0),
        Plugin::Transfers | Plugin::Editor | Plugin::Search | Plugin::Rclone => (Plugin::Files.bit(), 0),
        Plugin::Viewer => (Plugin::Files.bit(), Plugin::Analysis.bit()),
        Plugin::Files | Plugin::Terminal => (0,0)
    } }");
    catalog.push_str(&capabilities);
    catalog.push_str("_ => vec![id.kind().to_owned()] } }\n");
    fs::write(out.join("catalog.rs"), catalog).unwrap();
}
