"""GitHub release planning and asset verification. Requires Python 3.11+."""
import argparse
import os
from pathlib import Path
import re
import tarfile
import tomllib
import zipfile

from build import ROOT, catalog, extension
from install import MAC_BIN, digest

TARGETS = (
    "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu",
    "x86_64-apple-darwin", "aarch64-apple-darwin",
)


def plan(version, tag):
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?", version):
        raise ValueError(f"Invalid release version: {version}")
    if tag and tag != "v" + version:
        raise ValueError(f"Expected tag v{version}, got {tag}")
    return "stable" if tag and "-" not in version else "preview"


def filename(target, version, channel):
    suffix = "zip" if extension(target) == "dll" else "tar.gz"
    return f"Itinavis-{version}-{channel}-{target}.{suffix}"


def verify_payload(path, target):
    ext = extension(target)
    windows = ext == "dll"
    prefix = MAC_BIN if ext == "dylib" else ""
    if windows:
        with zipfile.ZipFile(path) as archive:
            names = archive.namelist()
    else:
        with tarfile.open(path) as archive:
            names = [entry.name for entry in archive if not entry.isdir()]
    if len(set(names)) != len(names) or any(
            n.startswith("/") or "\\" in n or {"..", "private", ".git"} & set(n.split("/")) for n in names):
        raise ValueError(f"Unexpected paths in {path}")
    expected = {"LICENSE", "SHA256SUMS", "ThirdPartyNotices.txt", "README.md", "README.ru.md"}
    expected.update(prefix + name + (".exe" if windows else "") for name in ("itinavis-ui", "itinavis-cli"))
    expected.update(("Install.cmd", "Install-Itinavis.ps1") if windows else ("install.py", "plugins.json"))
    modules = {prefix + "plugins/" + info["file"] for info in catalog(ext).values()}
    actual = {name for name in names if name.startswith(prefix + "plugins/") and not name.endswith("/")}
    if actual != modules or not expected.issubset(names):
        raise ValueError(f"Incorrect payload for {target}: {expected.difference(names)} {actual ^ modules}")


def verify_assets(directory, version, channel, targets=TARGETS, reference=None):
    names = {filename(target, version, channel) for target in targets}
    expected = names | {name + ".sha256" for name in names}
    found = {file.name for file in directory.iterdir()}
    if expected != found:
        raise ValueError(f"Missing or unexpected release assets: {expected ^ found}")
    for target in targets:
        name = filename(target, version, channel)
        sha = digest(directory / name)
        recorded = (directory / (name + ".sha256")).read_text("ascii").strip()
        if recorded.lower() != f"{sha}  {name}".lower() or not recorded.endswith("  " + name):
            raise ValueError(f"Invalid checksum for {name}")
        verify_payload(directory / name, target)
    if reference:
        for name in expected:
            if digest(directory / name) != digest(reference / name):
                raise ValueError(f"Published file differs from build: {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["plan", "verify"])
    parser.add_argument("--directory", type=Path, default=ROOT / "target/packages")
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--target", choices=TARGETS)
    args = parser.parse_args()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]["version"]
    tag = os.getenv("GITHUB_REF_NAME") if os.getenv("GITHUB_REF_TYPE") == "tag" else None
    channel = plan(version, tag)
    if args.command == "plan":
        values = f"version={version}\nchannel={channel}"
        print(values)
        if os.getenv("GITHUB_OUTPUT"):
            with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
                print(values, file=file)
    else:
        verify_assets(args.directory, version, channel, [args.target] if args.target else TARGETS, args.reference)


if __name__ == "__main__":
    main()
