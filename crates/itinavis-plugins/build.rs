//! Stage native modules beside Cargo's GUI and CLI. The standalone build
//! command can replace one module without invoking Cargo or linking either app.
use std::{env, fs, path::PathBuf, process::Command};

#[allow(dead_code)]
#[path = "../../sdk/native/plugin.rs"]
mod sdk;

fn main() {
    let source = PathBuf::from("../../plugins/modules");
    let sdk = PathBuf::from("../../sdk/native");
    let sdk_time = sdk
        .join("plugin.rs")
        .metadata()
        .unwrap()
        .modified()
        .unwrap();
    let mut catalog =
        String::from("fn bundled_dependencies(id: Plugin) -> (u64, u64) { match id {\n");
    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-changed={}", sdk.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let profile = out
        .ancestors()
        .find(|p| p.ends_with("build"))
        .and_then(|p| p.parent())
        .expect("Cargo profile directory");
    let dest = profile.join("plugins");
    fs::create_dir_all(&dest).unwrap();
    let extension = match env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        "windows" => "dll",
        "macos" => "dylib",
        _ => "so",
    };
    for file in fs::read_dir(source).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|s| s != "rs") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap();
        let plugin = sdk::Plugin::ALL
            .iter()
            .find(|p| p.id() == name)
            .unwrap_or_else(|| panic!("missing SDK slot for {name}"));
        let module = format!("{}-{name}.{extension}", plugin.kind());
        let installed = dest.join(&module);
        let built = out.join(&module);
        let definition = fs::read_to_string(&path).unwrap();
        let body = definition
            .split_once("register!")
            .unwrap()
            .1
            .split_once('{')
            .unwrap()
            .1;
        let slot = body.split_once(',').unwrap().0.trim();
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
        // Cargo providers include their registration alongside the actual
        // engine. Never overwrite them with a standalone registration stub.
        if PathBuf::from(format!("../itinavis-{name}-plugin/Cargo.toml")).is_file() {
            continue;
        }
        let contract = sdk
            .join(format!("{name}.rs"))
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(sdk_time);
        let newest = path
            .metadata()
            .unwrap()
            .modified()
            .unwrap()
            .max(sdk_time)
            .max(contract);
        if built
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|stamp| stamp >= newest)
        {
            if !installed.exists() {
                fs::copy(&built, installed).unwrap();
            }
            continue;
        }
        let mut rustc = Command::new(env::var_os("RUSTC").unwrap());
        if let Some(linker) = env::var_os("RUSTC_LINKER") {
            let mut option = std::ffi::OsString::from("linker=");
            option.push(linker);
            rustc.arg("-C").arg(option);
        }
        let status = rustc
            .arg(&path)
            .args([
                "--edition=2024",
                "--crate-type=cdylib",
                "-Copt-level=s",
                "-Cpanic=abort",
                "-Cstrip=symbols",
                "--crate-name",
                &format!("itinavis_{}", name.replace('-', "_")),
                "--target",
            ])
            .arg(env::var_os("TARGET").unwrap())
            .arg("-o")
            .arg(&built)
            .status()
            .expect("start plugin compiler");
        assert!(status.success(), "failed to build {name}");
        fs::copy(&built, installed).unwrap();
    }
    catalog.push_str("
        Plugin::LocalTerminal | Plugin::Telnet | Plugin::Serial | Plugin::Raw => (Plugin::Terminal.bit(), 0),
        Plugin::Transfers | Plugin::Editor | Plugin::Search | Plugin::Rclone => (Plugin::Files.bit(), 0),
        Plugin::Viewer => (Plugin::Files.bit(), Plugin::Analysis.bit()),
        Plugin::Files | Plugin::Terminal => (0,0)
    } }");
    fs::write(out.join("catalog.rs"), catalog).unwrap();
}
