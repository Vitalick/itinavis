"""Create native packages from the verified release staging directory."""
import errno
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import time
from urllib.request import urlopen
import xml.etree.ElementTree as ET
import zipfile

from install import MAC_BIN, digest, resolve
from windows_setup import compile_setup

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


VC_RUNTIME = "vcruntime140.dll"


def portable_files(modules):
    files = {name: "Itinavis/Itinavis.exe" if name == "itinavis-ui.exe" else "Itinavis/app/" + name
             for name in windows_files(modules)}
    for folder in ("", "app/"):
        files[folder + VC_RUNTIME] = "Itinavis/" + folder + VC_RUNTIME
    return files


def portable_runtime():
    # Use the redistributable supplied by Visual Studio, never a DLL from PATH.
    if "VCToolsRedistDir" in os.environ:
        roots = [Path(os.environ["VCToolsRedistDir"])]
    else:
        vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
        vs = subprocess.check_output([vswhere, "-latest", "-prerelease", "-products", "*",
                                      "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                                      "-property", "installationPath", "-utf8"], encoding="utf-8").strip()
        if not vs:
            raise ValueError("Install Visual Studio C++ x64 build tools or set VCToolsRedistDir")
        redist = Path(vs) / "VC/Redist/MSVC"
        roots = sorted((p for p in redist.iterdir() if p.name[0].isdigit()),
                       key=lambda p: tuple(map(int, p.name.split("."))), reverse=True)
    for root in roots:
        for dll in root.glob("x64/Microsoft.VC*.CRT/" + VC_RUNTIME):
            return dll
    raise ValueError("Missing x64 Visual C++ redistributable in VCToolsRedistDir")


def portable(stage, path, modules):
    files = portable_files(modules)
    runtime = portable_runtime()
    sources = {dst: runtime if Path(src).name == VC_RUNTIME else stage / src
               for src, dst in files.items()}
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        for dst, src in sources.items():
            archive.write(src, dst)
    unpack = stage.parent / "portable test"
    with zipfile.ZipFile(path) as archive:
        if sorted(archive.namelist()) != sorted(files.values()):
            raise ValueError("Unexpected portable files")
        archive.extractall(unpack)
    for dst, src in sources.items():
        if digest(unpack / dst) != digest(src):
            raise ValueError(f"Incorrect portable file: {dst}")
    root = unpack / "Itinavis"
    cli = root / "app/itinavis-cli.exe"
    check_cli([cli], modules, unpack)
    if (root / "data").exists():
        raise ValueError("Explicit workspace ignored")
    check_cli([cli], modules, unpack, portable=True)
    if not (root / "data").is_dir() or (root / "app/data").exists():
        raise ValueError("Invalid default portable profile")


WIX = "http://wixtoolset.org/schemas/v4/wxs"
WIX_VERSION = "5.0.2"
WIX_EXTENSIONS = ("WixToolset.UI.wixext", "WixToolset.Util.wixext")
PLUGIN_NAMES = {
    "analysis": "Disk usage analysis", "compat": "Compatibility plugins",
    "image": "Image viewer", "import": "Import connections", "network": "Network services",
    "table": "Table viewer", "web": "Web viewer", "webdav": "WebDAV",
}


def installer_ui(package):
    add = ET.SubElement
    add(add(package, "UI"), "EmbeddedUI", Id="Setup", SourceFile="Setup.dll")
    add(package, "Binary", Id="UpgradeActions", SourceFile="UpgradeActions.dll")
    add(package, "CustomAction", Id="RestoreInstallation", BinaryRef="UpgradeActions",
        DllEntry="RestoreInstallation", Execute="immediate", Return="check")
    # Silent installs skip the embedded UI. Restore the original context before
    # FindRelatedProducts so a machine installation cannot become a second copy.
    for sequence in ("InstallUISequence", "InstallExecuteSequence"):
        actions = add(package, sequence)
        add(actions, "Custom", Action="RestoreInstallation",
            Before="FindRelatedProducts", Condition="NOT Installed AND NOT REMOVE")
        if sequence == "InstallExecuteSequence":
            # Keep ownership of selected shortcut components but never
            # recreate the links (including ones the user deleted).
            add(actions, "CreateShortcuts", Condition="NOT WIX_UPGRADE_DETECTED")
    add(package, "SetProperty", Id="ARPINSTALLLOCATION", Value="[INSTALLFOLDER]",
        After="CostFinalize", Sequence="execute")
    add(package, "Property", Id="INSTALLFOLDER", Secure="yes")
    add(package, "Property", Id="ARPNOMODIFY", Value="1")
    add(package, "Property", Id="ARPNOREPAIR", Value="1")


def wix_source(stage, version, modules):
    root = ET.Element("Wix", xmlns=WIX)
    add = ET.SubElement
    package = add(root, "Package", Name="Itinavis", Manufacturer="Itinavis",
                  Version=version.split("-")[0], Scope="perUserOrMachine", InstallerVersion="500",
                  UpgradeCode="F19E820C-52A5-49A8-BB76-0D0B7D52A7AE")
    # Register shared components before retiring the previous MSI. Keep their
    # key paths stable so Windows never removes them during the handover.
    add(package, "MajorUpgrade", AllowSameVersionUpgrades="yes", Schedule="afterInstallExecute",
        DowngradeErrorMessage="A newer version of Itinavis is already installed.")
    add(package, "MediaTemplate", EmbedCab="yes", CompressionLevel="high")
    add(package, "Icon", Id="Itinavis.ico", SourceFile=str(HERE / "itinavis.ico"))
    add(package, "Property", Id="ARPPRODUCTICON", Value="Itinavis.ico")
    installer_ui(package)
    add(package, "StandardDirectory", Id="ProgramMenuFolder")
    add(package, "StandardDirectory", Id="DesktopFolder")
    base = add(package, "StandardDirectory", Id="ProgramFiles64Folder")
    app = add(base, "Directory", Id="INSTALLFOLDER", Name="Itinavis")
    plugins = add(app, "Directory", Id="PluginFolder", Name="plugins") if modules else None
    feature = add(package, "Feature", Id="Main", Title="Itinavis", Level="1", AllowAbsent="no")
    for key, directory, title, level in [
        ("Desktop", "DesktopFolder", "Desktop shortcut", "2"),
        ("StartMenu", "ProgramMenuFolder", "Start menu shortcut", "1"),
    ]:
        # Use the executable's embedded icon. MSI's icon cache belongs to
        # a single ProductCode and disappears when that package is retired.
        shortcut = add(app, "Component", Id=key + "Shortcut", Guid="*")
        add(shortcut, "Shortcut", Id="Itinavis" + key, Name="Itinavis", Directory=directory,
            WorkingDirectory="INSTALLFOLDER", Target="[#F_itinavis_ui.exe]")
        add(shortcut, "RegistryValue", Root="HKMU", Key=r"Software\Itinavis", Name=key + "Shortcut",
            Type="integer", Value="1", KeyPath="yes")
        option = add(package, "Feature", Id=key, Title=title, Level=level, AllowAdvertise="no")
        add(option, "ComponentRef", Id=key + "Shortcut")
    files = {}
    for name in windows_files(modules):
        key = Path(name).name.replace("-", "_")
        directory = plugins if name.startswith("plugins/") else app
        component = add(directory, "Component", Id="C_" + key, Guid="*")
        add(component, "File", Id="F_" + key, Source=str(stage / name), KeyPath="yes")
        if name == "itinavis-ui.exe":
            add(component, "RegistryValue", Root="HKMU", Key=r"Software\Itinavis", Name="InstallFolder",
                Type="string", Value="[INSTALLFOLDER]")
        files["F_" + key] = name
        if directory is app:
            add(feature, "ComponentRef", Id="C_" + key)
    for key in modules:
        plugin = add(package, "Feature", Id="PLUGIN_" + key.upper().replace("-", "_"),
                     Title=PLUGIN_NAMES.get(key, key.upper()), Level="1", AllowAdvertise="no")
        for dependency in resolve(modules, [key]):
            add(plugin, "ComponentRef", Id="C_" + modules[dependency]["file"].replace("-", "_"))
    return ET.ElementTree(root), files


def wix_env():
    # WiX 5 targets .NET 6. Roll forward for this tool only, including on SDKs
    # that do not support the tool install --allow-roll-forward flag.
    return dict(os.environ, DOTNET_ROLL_FORWARD="Major")


def wix_version(wix):
    if not wix.is_file():
        return None
    try:
        result = subprocess.run([wix, "--version"], env=wix_env(), capture_output=True, text=True)
    except OSError:
        return None
    return result.stdout.strip().partition("+")[0] if not result.returncode else None


def ensure_wix(target):
    """Keep the MSI tool and both extensions local to the build."""
    wix = target / "release/wix/wix.exe"
    previous = target / "wix/wix.exe"
    if not wix.is_file() and wix_version(previous) == WIX_VERSION:
        wix = previous
    if not wix.is_file():
        dotnet = shutil.which("dotnet")
        if not dotnet:
            raise SystemExit("Building an MSI requires the .NET SDK 8 or later. "
                             "Install the SDK, check dotnet --list-sdks and retry.")
        command = [dotnet, "tool", "install", "wix", "--version", WIX_VERSION, "--tool-path", wix.parent]
        if subprocess.run(command).returncode or not wix.is_file():
            raise SystemExit(f"Could not install WiX {WIX_VERSION}. Check the .NET SDK and NuGet access.")
    if wix_version(wix) != WIX_VERSION:
        raise SystemExit(f"Expected WiX {WIX_VERSION} at {wix}. Check the tool and the .NET runtime.")

    extensions = []
    for name in WIX_EXTENSIONS:
        dll = wix.parent / ".wix/extensions" / name / WIX_VERSION / "wixext5" / (name + ".dll")
        if not dll.is_file():
            package = f"{name}/{WIX_VERSION}"
            result = subprocess.run([wix, "extension", "add", package], cwd=wix.parent, env=wix_env())
            if result.returncode or not dll.is_file():
                raise SystemExit(f"Could not install WiX extension {package}. Check NuGet access.")
        extensions.extend(["-ext", dll])
    return wix, extensions


def msi(stage, path, modules, version, wix, extensions, logo):
    scratch = stage.parent
    compile_setup(scratch, wix.parent, modules, logo)
    source, files = wix_source(stage, version, modules)
    source.write(scratch / "package.wxs", encoding="utf-8", xml_declaration=True)
    subprocess.run([wix, "build", "-arch", "x64", *extensions, "-o", path, "-intermediateFolder", "obj",
                    "package.wxs"], cwd=scratch, env=wix_env(), check=True)
    subprocess.run(["pwsh", "-NoProfile", "-File", HERE / "Sign-Installer.ps1", "-Path", path], check=True)
    # Inspect the embedded cabinet without installing on the build host.
    subprocess.run([wix, "msi", "decompile", path, "-x", "payload", "-o", "check.wxs"],
                   cwd=scratch, env=wix_env(), check=True)
    extracted = scratch / "payload/File"
    if {p.name for p in extracted.iterdir()} != set(files):
        raise ValueError("Incorrect MSI cabinet contents")
    for key, name in files.items():
        if digest(extracted / key) != digest(stage / name):
            raise ValueError(f"Incorrect MSI file: {name}")
    check_cli([stage / "itinavis-cli.exe"], modules, scratch)


DMG_LOCATIONS = {"Itinavis.app": (140, 120), "Applications": (500, 120)}
DMG_WINDOW = ((100, 100), (640, 320))


def dmg_artwork(action, path):
    subprocess.run(["/usr/bin/osascript", "-l", "JavaScript", HERE / "dmg.js", action, path], check=True)


def applications_bookmark():
    from mac_alias import bookmark

    def properties(flag):
        # Core Foundation property flags, mask of known flags and reserved field.
        return bookmark.Data(struct.pack("<QQQ", flag, flag, 0))

    # Resolve from the user's startup disk. A bookmark made from the build
    # machine's folder also records its volume UUID and file IDs.
    return bookmark.Bookmark([(1, {
        bookmark.kBookmarkPath: ["Applications"],
        bookmark.kBookmarkVolumeIsRoot: True,
        bookmark.kBookmarkCreationOptions: 1 << 10,  # NSURLBookmarkCreationSuitableForBookmarkFile
        bookmark.kBookmarkFileProperties: properties(bookmark.kCFURLResourceIsDirectory),
        bookmark.kBookmarkVolumeProperties: properties(bookmark.kCFURLVolumeIsLocal),
    })]).to_bytes()


def verify_finder_layout(mount):
    from ds_store import DSStore

    with DSStore.open(str(mount / ".DS_Store"), "r") as store:
        view = store["."]["icvp"]
        window = store["."]["bwsp"]
        locations = {name: tuple(store[name]["Iloc"][:2]) for name in DMG_LOCATIONS}
        if (locations != DMG_LOCATIONS or view["iconSize"] != 128 or view["arrangeBy"] != "none"
                or view["backgroundType"] != 2 or not view["backgroundImageAlias"]
                or not (mount / ".background.tiff").is_file()
                or window["WindowBounds"] != "{{%d, %d}, {%d, %d}}" % (*DMG_WINDOW[0], *DMG_WINDOW[1])
                or window["ShowSidebar"] or window["ShowToolbar"]):
            raise ValueError("Unexpected Finder layout in DMG")
    dmg_artwork("verify", mount / "Applications")


def detach_dmg(mount):
    for attempt in range(4):
        try:
            subprocess.run(["hdiutil", "detach", mount], check=True)
            return
        except subprocess.CalledProcessError as error:
            if error.returncode != errno.EBUSY or attempt == 3:
                raise
            time.sleep(0.5)


def dmg(stage, path, modules):
    from dmgbuild import build_dmg

    scratch = stage.parent
    volume = scratch / "volume"
    app = volume / "Itinavis.app"
    shutil.copytree(stage / app.name, app)
    for name in NOTICES:
        shutil.copyfile(stage / name, app / "Contents/Resources" / name)
    resources = app / "Contents/Resources"
    background = scratch / "arrow.tiff"
    dmg_artwork("background", background)
    shortcut = volume / "Applications"
    shortcut.write_bytes(applications_bookmark())
    dmg_artwork("shortcut", shortcut)
    binaries = volume / MAC_BIN
    for code in [*sorted((binaries / "plugins").glob("*.dylib")), binaries / "itinavis-cli", app]:
        subprocess.run(["codesign", "--force", "--sign", "-", code], check=True)
    # Hiding the .app extension adds FinderInfo after signing and fails strict verification.
    build_dmg(str(path), "Itinavis", settings={
        "format": "UDZO", "files": [str(app), str(shortcut)],
        "icon": str(resources / "Itinavis.icns"),
        "background": str(background), "window_rect": DMG_WINDOW,
        "default_view": "icon-view", "arrange_by": None, "icon_locations": DMG_LOCATIONS,
        "icon_size": 128, "text_size": 14, "show_toolbar": False, "show_sidebar": False,
    })
    subprocess.run(["hdiutil", "verify", path], check=True)
    mount = scratch / "mounted"
    subprocess.run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, path], check=True)
    try:
        if {p.name for p in mount.iterdir() if not p.name.startswith(".")} != set(DMG_LOCATIONS):
            raise ValueError("Unexpected DMG layout")
        verify_finder_layout(mount)
        subprocess.run(["codesign", "--verify", "--deep", "--strict", mount / app.name], check=True)
        check_cli([mount / MAC_BIN / "itinavis-cli"], modules, scratch)
    finally:
        detach_dmg(mount)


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
