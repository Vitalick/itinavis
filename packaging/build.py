#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11.4"
# dependencies = [
#     "dmgbuild==1.6.7; sys_platform == 'darwin'",
#     "ds-store==1.3.3; sys_platform == 'darwin'",
#     "mac-alias==2.2.4; sys_platform == 'darwin'",
# ]
# ///
"""Build registered providers, verify the staging tree and produce native packages."""
import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import struct
import subprocess
import tempfile

import native
from install import MAC_BIN, digest, install, resolve, verify

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
BINARIES = ("itinavis-ui", "itinavis-cli")
DOC_LANGUAGES = (("en", ".md"), ("ru", ".ru.md"), ("zh", ".zh.md"))
DOC_TITLES = (
    "README", "PLUGINS", "docs/USER_GUIDE", "docs/BUILD", "docs/STYLE_REFERENCE",
    "crates/itinavis-cli/README", "sdk/itinavis-viewer-sdk/README",
)
SHARED_IMAGES = (
    "docs/images/itinavis.png", "docs/images/ligatures-off.png", "docs/images/ligatures-on.png",
    "docs/images/roadmap/sidebar-trees.webp", "docs/images/roadmap/terminal-font-dark.webp",
    "docs/images/roadmap/terminal-font-light.webp",
    *(f"docs/images/{name}-en.png" for name in (
        "active", "batch-demo", "batch", "command-editor", "command-value", "confirm",
        "connection-menu", "create-ssh-key", "delete", "detach-demo", "detach", "direct-demo",
        "direct", "editor-appearance", "enter-host", "file-search", "font", "font-picker",
        "four-panes-demo", "four-panes", "home-host", "hostname-demo", "hostname", "import-settings",
        "installer", "linked-demo", "linked", "master-password", "move-pane-demo", "move-pane",
        "parameter-demo", "parameter", "paused", "preview-demo", "preview", "queue-demo", "queue",
        "quick-connect", "quick-error", "quick-stream", "recipients", "remove-master-password",
        "saved-commands", "saved-credentials", "search-editor", "search-terminal", "server-menu",
        "sftp-copy-demo", "sftp-copy", "sidebar-selection", "space-demo", "space", "ssh-log",
        "tab-drag-demo", "tab-drag", "terminal-encodings", "terminal-profiles", "update-check", "update",
        "workspace-demo", "workspace",
    )),
)
DOCUMENTS = (
    "LICENSE", "ROADMAP.md",
    *(title + suffix for title in DOC_TITLES for _, suffix in DOC_LANGUAGES),
    *(f"docs/images/overview-{lang}.png" for lang, _ in DOC_LANGUAGES),
    *SHARED_IMAGES,
    "sdk/itinavis-viewer-sdk/src/languages.rs",
    "sdk/itinavis-viewer-sdk/examples/flow-syntax.rs",
    "sdk/itinavis-viewer-sdk/examples/plugin.json",
)


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8")


def host():
    return re.search(r"^host: (\S+)", output("rustc", "-vV"), re.M)[1]


def extension(platform):
    return "dylib" if platform.endswith("-apple-darwin") else "dll" if "-windows-" in platform else "so"


def catalog(ext):
    slots, kinds, modules = {}, {}, {}
    for line in (ROOT / "sdk/native/plugin.rs").read_text("utf-8").splitlines():
        match = re.fullmatch(r'\s+(\w+)\s*=\s*\d+\s*=>\s*"([a-z0-9-]+)",\s*"([a-z]+)",', line)
        if match:
            slot, key, kind = match.groups()
            slots[slot], kinds[key] = key, kind
    providers = {d.name[:-7]: d for d in sorted((ROOT / "plugins").glob("*-plugin")) if d.is_dir()}
    for key, directory in providers.items():
        if ext != "dll" and key in ("compat", "pdf"):
            continue
        if not (directory / "Cargo.toml").is_file() or key not in kinds:
            raise ValueError(f"Unregistered provider: {key}")
        text = (directory / "register.rs").read_text("utf-8")
        match = re.search(r"^\s+requires:\s*\[([^\]]*)\]", text, re.M)
        if not match:
            raise ValueError(f"No dependency declaration for {key}")
        required = [slots[s.strip()] for s in match[1].split(",") if s.strip()]
        modules[key] = {"file": f"{kinds[key]}-{key}.{ext}",
                        "requires": [s for s in required if s in providers]}
    if not modules:
        raise ValueError("No registered plugins")
    resolve(modules, modules)
    return modules


def library(key, ext):
    prefix = "" if ext == "dll" else "lib"
    return prefix + "itinavis_" + key.replace("-", "_") + "_plugin." + ext


def stage_plugins(args):
    ext = extension(host())
    modules = catalog(ext)
    keys = resolve(modules, args.name or modules)
    cargo = ["cargo", "build", "--locked", "--lib", "--message-format=json-render-diagnostics"]
    if args.release:
        cargo.append("--release")
    if args.offline:
        cargo.append("--offline")
    cargo.extend(["-p", "itinavis-plugins"])
    for key in keys:
        cargo.extend(["-p", f"itinavis-{key}-plugin"])
    messages = [json.loads(line) for line in output(*cargo).splitlines()]
    artifacts = {Path(p).name: Path(p) for item in messages
                 if item["reason"] == "compiler-artifact" and "cdylib" in item["target"]["crate_types"]
                 for p in item["filenames"]}
    for key in keys:
        src = artifacts[library(key, ext)]
        dst = src.parent / "plugins" / modules[key]["file"]
        if dst.parent.is_symlink() or dst.is_symlink() or not src.stat().st_size:
            raise ValueError(f"Invalid plugin path: {dst}")
        dst.parent.mkdir(exist_ok=True)
        sha = digest(src)
        if not dst.exists() or digest(dst) != sha:
            with tempfile.TemporaryDirectory(dir=dst.parent) as tmp:
                candidate = Path(tmp) / dst.name
                shutil.copy2(src, candidate)
                if digest(candidate) != sha:
                    raise ValueError(f"Changed during staging: {src}")
                os.replace(candidate, dst)
        print(dst)


def icon_images():
    ico = (HERE / "itinavis.ico").read_bytes()
    images = {}
    for i in range(struct.unpack_from("<H", ico, 4)[0]):
        edge, size, offset = struct.unpack_from("<B7xII", ico, 6 + 16 * i)
        edge = edge or 256
        png = ico[offset:offset + size]
        if png[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack_from(">II", png, 16) != (edge, edge):
            raise ValueError(f"Invalid icon at {edge}px")
        images[edge] = png
    return images


def mac_icon():
    images = icon_images()
    chunks = {b"icp4": 16, b"icp5": 32, b"ic07": 128, b"ic08": 256, b"ic11": 32, b"ic12": 64, b"ic13": 256}
    body = b"".join(tag + struct.pack(">I", len(images[edge]) + 8) + images[edge]
                    for tag, edge in chunks.items())
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def notices(packages):
    texts = ["Itinavis", (ROOT / "LICENSE").read_text("utf-8"), "Third-party components",
             "Itinavis application icon", (HERE / "itinavis-icon.LICENSE").read_text("utf-8")]
    for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
        if not package["source"] and not Path(package["manifest_path"]).is_relative_to(ROOT / "vendor"):
            continue
        key, version = package["name"], package["version"]
        texts.extend([f"{key} {version}  {package['license'] or ''}", f"https://crates.io/crates/{key}/{version}"])
        if key == "two-face":
            texts.append((HERE / f"two-face-{version}.NOTICE").read_text("utf-8"))
        for path in sorted(Path(package["manifest_path"]).parent.iterdir()):
            if path.is_file() and re.match(r"^(LICEN[CS]E|COPYING|NOTICE|COPYRIGHT)([-._].*)?$", path.name, re.I):
                texts.append(path.read_text("utf-8", errors="replace"))
    return "\n".join(texts) + "\n"


def stage_package(stage, release, target, version, packages, modules):
    mac = target.endswith("-apple-darwin")
    prefix = MAC_BIN if mac else ""
    for doc in DOCUMENTS:
        dst = stage / doc
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / doc, dst)
    (stage / "ThirdPartyNotices.txt").write_text(notices(packages), encoding="utf-8")
    windows = extension(target) == "dll"
    if windows:
        for name in ("Portable.cmd", "Install.cmd", "Install-Itinavis.ps1"):
            shutil.copyfile(HERE / name, stage / name)
    else:
        (stage / "plugins.json").write_text(json.dumps({"target": target, "modules": modules}, indent=2), encoding="utf-8")
        shutil.copyfile(HERE / "install.py", stage / "install.py")
        (stage / "install.py").chmod(0o755)
    binaries = stage / prefix
    binaries.mkdir(parents=True, exist_ok=True)
    for binary in BINARIES:
        if windows:
            binary += ".exe"
        digest(release / binary)
        shutil.copyfile(release / binary, binaries / binary)
        (binaries / binary).chmod(0o755)
    for key, metadata in modules.items():
        src = release / "plugins" / metadata["file"]
        artifact = release / library(key, extension(target))
        if digest(src) != digest(artifact):
            raise ValueError(f"Stale plugin: {key}")
        dst = binaries / "plugins" / src.name
        dst.parent.mkdir(exist_ok=True)
        shutil.copyfile(src, dst)
        dst.chmod(0o755)
        if digest(dst) != digest(artifact):
            raise ValueError(f"Plugin changed during packaging: {key}")
    if mac:
        contents = binaries.parent
        number = version.split("-")[0]
        info = dict(CFBundleDevelopmentRegion="en", CFBundleDisplayName="Itinavis", CFBundleName="Itinavis",
                    CFBundleIdentifier="io.github.Vitalick.itinavis", CFBundleInfoDictionaryVersion="6.0",
                    CFBundleVersion=number, CFBundleShortVersionString=number, CFBundlePackageType="APPL",
                    CFBundleExecutable="itinavis-ui", CFBundleIconFile="Itinavis.icns", NSHighResolutionCapable=True,
                    NSAppleEventsUsageDescription="Itinavis asks Finder to open the Trash or show Get Info when you choose those commands.")
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        (contents / "Resources").mkdir()
        (contents / "Resources/Itinavis.icns").write_bytes(mac_icon())
    sums = "".join(f"{digest(path)}  {path.relative_to(stage).as_posix()}\n"
                   for path in sorted(stage.rglob("*")) if path.is_file())
    (stage / "SHA256SUMS").write_text(sums, encoding="ascii")
    if mac:
        for binary in BINARIES:
            (stage / binary).symlink_to(prefix + binary)


def smoke(root, modules, scratch, mac):
    verify(root)
    if mac:
        contents = root / "Itinavis.app/Contents"
        subprocess.run(["plutil", "-lint", contents / "Info.plist"], check=True)
        subprocess.run(["iconutil", "-c", "iconset", "-o", scratch / "icon.iconset",
                        contents / "Resources/Itinavis.icns"], check=True)
        for binary in BINARIES:
            if os.readlink(root / binary) != MAC_BIN + binary:
                raise ValueError(f"Invalid macOS launcher: {binary}")
    for binary in BINARIES:
        if not os.access(root / binary, os.X_OK):
            raise ValueError(f"Missing executable: {binary}")

    native.check_cli([root / "itinavis-cli"], modules, scratch)
    dest = scratch / ("Installed.app" if mac else "installed")
    cli = dest / ("Contents/MacOS/itinavis-cli" if mac else "itinavis-cli")
    if modules:
        install(root, dest, ["sftp"])
        native.check_cli([cli], {"ssh", "sftp"}, scratch)
        plugin = cli.parent / "plugins" / modules["sftp"]["file"]
        plugin.write_bytes(b"old version")
        install(root, dest, ["json"])
        native.check_cli([cli], {"ssh", "sftp", "json"}, scratch)
    install(root, dest, everything=True)
    native.check_cli([cli], modules, scratch)


def package(args):
    platform = host()
    ext = extension(platform)
    meta = json.loads(output("cargo", "metadata", "--locked", "--offline", "--format-version", "1",
                             "--filter-platform", platform))
    version = next(p["version"] for p in meta["packages"] if p["name"] == "itinavis-ui")
    target = Path(meta["target_directory"])
    if ext == "dll":
        wix, extensions = native.ensure_wix(target)
    dest = target / "packages"
    dest.mkdir(exist_ok=True)
    suffix = "-core" if args.core_only else ""
    names = native.filenames(platform, version, args.channel + suffix)
    modules = {} if args.core_only else catalog(ext)
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        scratch = Path(tmp)
        stage = scratch / "stage"
        stage.mkdir()
        stage_package(stage, target / "release", platform, version, meta["packages"], modules)
        if ext == "dll":
            native.portable(stage, scratch / names[1], modules)
            native.msi(stage, scratch / names[0], modules, version, wix, extensions, icon_images()[64])
            if args.test_install:
                test = ["pwsh", "-NoProfile", "-File", HERE / "Test-Install.ps1", "-Source", stage]
                if args.core_only:
                    test.append("-CoreOnly")
                subprocess.run(test, check=True)
        else:
            smoke(stage, modules, scratch, ext == "dylib")
            if ext == "dylib":
                native.dmg(stage, scratch / names[0], modules)
            else:
                native.appimage(stage, scratch / names[0], modules, icon_images()[256])
        for name in names:
            os.replace(scratch / name, dest / name)
            (dest / (name + ".sha256")).write_text(f"{digest(dest/name)}  {name}\n", encoding="ascii")
            print(dest / name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    build = commands.add_parser("plugins")
    build.add_argument("--release", action="store_true")
    build.add_argument("--offline", action="store_true")
    build.add_argument("--name", action="append", help="Plugin ID, repeatable")
    build.set_defaults(run=stage_plugins)
    pkg = commands.add_parser("package")
    pkg.add_argument("--channel", choices=("preview", "stable"), default="preview")
    pkg.add_argument("--core-only", action="store_true")
    pkg.add_argument("--test-install", action="store_true", help="Run Windows installer migration tests")
    pkg.set_defaults(run=package)
    options = parser.parse_args()
    options.run(options)
