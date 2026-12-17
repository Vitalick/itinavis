"""Create native packages from the verified release staging directory."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from urllib.request import urlopen
import xml.etree.ElementTree as ET
import zipfile

from install import MAC_BIN, digest

HERE = Path(__file__).resolve().parent
NOTICES = ("LICENSE", "ThirdPartyNotices.txt")
RUNTIME = "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SIZE = 944632
RUNTIME_SHA256 = "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"


def filenames(target, version, channel):
    if target.endswith("-apple-darwin"):
        suffixes = ["dmg"]
    elif target == "x86_64-pc-windows-msvc":
        suffixes = ["msi", "portable.zip"]
    elif target == "x86_64-unknown-linux-gnu":
        suffixes = ["AppImage"]
    else:
        raise ValueError(f"No native package for {target}")
    return [f"Itinavis-{version}-{channel}-{target}.{suffix}" for suffix in suffixes]


def check_cli(command, modules, scratch, portable=False):
    env = os.environ.copy()
    env.pop("ITINAVIS_DISABLE_PLUGINS", None)
    args = [] if portable else ["--workspace", scratch / "profile"]
    data = subprocess.check_output([*command, *args, "plugins"], cwd=scratch, env=env)
    rows = json.loads(data)["plugins"]
    ready = {p["id"] for p in rows if not p["builtin"] and p["enabled"] and p["status"] == "ready"}
    if ready != set(modules) or not any(p["builtin"] and p["enabled"] for p in rows):
        raise ValueError(f"Incorrect plugins at {command}: {ready}")


def windows_files(modules):
    return ["itinavis-ui.exe", "itinavis-cli.exe", *NOTICES,
            *("plugins/" + info["file"] for info in modules.values())]


def portable_files(modules):
    return {name: "Itinavis/Itinavis.exe" if name == "itinavis-ui.exe" else "Itinavis/app/" + name
            for name in windows_files(modules)}


def portable(stage, path, modules):
    files = portable_files(modules)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        for src, dst in files.items():
            archive.write(stage / src, dst)
    unpack = stage.parent / "portable test"
    with zipfile.ZipFile(path) as archive:
        if sorted(archive.namelist()) != sorted(files.values()):
            raise ValueError("Unexpected portable files")
        archive.extractall(unpack)
    for src, dst in files.items():
        if digest(unpack / dst) != digest(stage / src):
            raise ValueError(f"Incorrect portable file: {dst}")
    root = unpack / "Itinavis"
    cli = root / "app/itinavis-cli.exe"
    check_cli([cli], modules, unpack)
    if (root / "data").exists():
        raise ValueError("Explicit workspace ignored")
    check_cli([cli], modules, unpack, portable=True)
    if not (root / "data").is_dir() or (root / "app/data").exists():
        raise ValueError("Invalid default portable profile")


def wix_source(stage, version, modules):
    root = ET.Element("Wix", xmlns="http://wixtoolset.org/schemas/v4/wxs")
    add = ET.SubElement
    package = add(root, "Package", Name="Itinavis", Manufacturer="Itinavis",
                  Version=version.split("-")[0], Scope="perMachine", InstallerVersion="500",
                  UpgradeCode="F19E820C-52A5-49A8-BB76-0D0B7D52A7AE")
    add(package, "MajorUpgrade", AllowSameVersionUpgrades="yes",
        DowngradeErrorMessage="A newer version of Itinavis is already installed.")
    add(package, "MediaTemplate", EmbedCab="yes", CompressionLevel="high")
    add(package, "Icon", Id="Itinavis.ico", SourceFile=str(HERE / "itinavis.ico"))
    add(package, "Property", Id="ARPPRODUCTICON", Value="Itinavis.ico")
    add(package, "StandardDirectory", Id="ProgramMenuFolder")
    base = add(package, "StandardDirectory", Id="ProgramFiles64Folder")
    app = add(base, "Directory", Id="INSTALLFOLDER", Name="Itinavis")
    plugins = add(app, "Directory", Id="PluginFolder", Name="plugins") if modules else None
    feature = add(package, "Feature", Id="Main", Title="Itinavis", Level="1")
    files = {}
    for name in windows_files(modules):
        key = Path(name).name.replace("-", "_")
        directory = plugins if name.startswith("plugins/") else app
        component = add(directory, "Component", Id="C_" + key, Guid="*")
        file = add(component, "File", Id="F_" + key, Source=str(stage / name), KeyPath="yes")
        files["F_" + key] = name
        if name == "itinavis-ui.exe":
            add(file, "Shortcut", Id="ItinavisStart", Name="Itinavis", Directory="ProgramMenuFolder",
                WorkingDirectory="INSTALLFOLDER", Advertise="yes", Icon="Itinavis.ico")
        add(feature, "ComponentRef", Id="C_" + key)
    return ET.ElementTree(root), files


def msi(stage, path, modules, version):
    scratch = stage.parent
    local = scratch.parent / "wix/wix.exe"
    wix = local if local.is_file() else "wix"
    source, files = wix_source(stage, version, modules)
    source.write(scratch / "package.wxs", encoding="utf-8", xml_declaration=True)
    subprocess.run([wix, "build", "-arch", "x64", "-o", path, "-intermediateFolder", "obj",
                    "package.wxs"], cwd=scratch, check=True)
    # Inspect the embedded cabinet without installing on the build host.
    subprocess.run([wix, "msi", "decompile", path, "-x", "payload", "-o", "check.wxs"],
                   cwd=scratch, check=True)
    extracted = scratch / "payload/File"
    if {p.name for p in extracted.iterdir()} != set(files):
        raise ValueError("Incorrect MSI cabinet contents")
    for key, name in files.items():
        if digest(extracted / key) != digest(stage / name):
            raise ValueError(f"Incorrect MSI file: {name}")
    check_cli([stage / "itinavis-cli.exe"], modules, scratch)



def dmg(stage, path, modules):
    scratch = stage.parent
    volume = scratch / "volume"
    app = volume / "Itinavis.app"
    shutil.copytree(stage / app.name, app)
    for name in NOTICES:
        shutil.copyfile(stage / name, app / "Contents/Resources" / name)
    binaries = volume / MAC_BIN
    for code in [*sorted((binaries / "plugins").glob("*.dylib")), binaries / "itinavis-cli", app]:
        subprocess.run(["codesign", "--force", "--sign", "-", code], check=True)
    (volume / "Applications").symlink_to("/Applications")
    subprocess.run(["hdiutil", "create", "-volname", "Itinavis", "-srcfolder", volume,
                    "-format", "UDZO", path], check=True)
    subprocess.run(["hdiutil", "verify", path], check=True)
    mount = scratch / "mounted"
    subprocess.run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, path], check=True)
    try:
        if {p.name for p in mount.iterdir() if not p.name.startswith(".")} != {"Itinavis.app", "Applications"} \
                or os.readlink(mount / "Applications") != "/Applications":
            raise ValueError("Unexpected DMG layout")
        subprocess.run(["codesign", "--verify", "--deep", "--strict", mount / app.name], check=True)
        check_cli([mount / MAC_BIN / "itinavis-cli"], modules, scratch)
    finally:
        subprocess.run(["hdiutil", "detach", mount], check=True)


def appdir(stage, icon):
    root = stage.parent / "Itinavis.AppDir"
    binaries = root / "usr/bin"
    binaries.mkdir(parents=True)
    for name in ("itinavis-ui", "itinavis-cli"):
        shutil.copy2(stage / name, binaries / name)
    if (stage / "plugins").is_dir():
        shutil.copytree(stage / "plugins", binaries / "plugins")
    docs = root / "usr/share/doc/itinavis"
    docs.mkdir(parents=True)
    for name in NOTICES:
        shutil.copyfile(stage / name, docs / name)
    (root / "itinavis.png").write_bytes(icon)
    (root / ".DirIcon").symlink_to("itinavis.png")
    (root / "itinavis.desktop").write_text(
        "[Desktop Entry]\nType=Application\nName=Itinavis\nExec=itinavis-ui %f\n"
        "Icon=itinavis\nTerminal=false\nCategories=Utility;FileManager;\n", encoding="utf-8")
    launcher = root / "AppRun"
    launcher.write_text('''#!/bin/sh
set -eu
here=$(dirname "$(readlink -f "$0")")
if [ "$#" -gt 0 ] && [ "$1" = --cli ]; then
    shift
    exec "$here/usr/bin/itinavis-cli" "$@"
fi
exec "$here/usr/bin/itinavis-ui" "$@"
''', encoding="utf-8", newline="\n")
    launcher.chmod(0o755)
    return root


def bundle_xkb(root):
    # Keep the loader path local to the GUI. A terminal opened from Itinavis
    # must not inherit library overrides for unrelated programs.
    lib = root / "usr/lib"
    lib.mkdir()
    notices = root / "usr/share/doc/itinavis/ThirdPartyNotices.txt"
    with notices.open("a", encoding="utf-8") as file:
        file.write("\nAppImage type2-runtime 20251108\n")
        file.write((HERE / "type2-runtime-20251108.LICENSE").read_text("utf-8"))
        for package, soname in (("libxkbcommon0", "libxkbcommon.so.0"),
                                ("libxkbcommon-x11-0", "libxkbcommon-x11.so.0"),
                                ("libxcb-xkb1", "libxcb-xkb.so.1")):
            shutil.copyfile(Path("/usr/lib/x86_64-linux-gnu") / soname, lib / soname)
            file.write(f"\n{soname}\n")
            file.write((Path("/usr/share/doc") / package / "copyright").read_text("utf-8"))
    gui = root / "usr/bin/itinavis-ui"
    subprocess.run(["patchelf", "--force-rpath", "--set-rpath", "$ORIGIN/../lib", gui], check=True)
    links = subprocess.check_output(["ldd", gui], text=True)
    resolved = {Path(line.split(" => ", 1)[1].rsplit(" (", 1)[0]).resolve()
                for line in links.splitlines() if " => /" in line}
    if "not found" in links or not set(lib.iterdir()) <= resolved:
        raise ValueError(f"Unresolved AppImage dependencies: {links}")


def appimage(stage, path, modules, icon):
    scratch = stage.parent
    root = appdir(stage, icon)
    bundle_xkb(root)
    if os.getenv("ITINAVIS_APPIMAGE_RUNTIME"):
        runtime = Path(os.environ["ITINAVIS_APPIMAGE_RUNTIME"]).read_bytes()
    else:
        with urlopen(RUNTIME, timeout=90) as response:
            runtime = response.read()
    if len(runtime) != RUNTIME_SIZE or hashlib.sha256(runtime).hexdigest() != RUNTIME_SHA256:
        raise ValueError("AppImage runtime checksum mismatch")
    image = scratch / "filesystem.squashfs"
    subprocess.run(["mksquashfs", root, image, "-noappend", "-all-root", "-no-progress",
                    "-comp", "gzip"], check=True)
    with path.open("wb") as stream, image.open("rb") as data:
        stream.write(runtime)
        shutil.copyfileobj(data, stream)
    path.chmod(0o755)
    check_cli([path, "--appimage-extract-and-run", "--cli"], modules, scratch)
