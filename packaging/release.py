# /// script
# requires-python = ">=3.11.4"
# dependencies = []
# ///
"""GitHub release planning and asset verification."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import tomllib
import zipfile

from build import ROOT, catalog
from install import digest
from native import filenames, portable_files, RUNTIME_SHA256, RUNTIME_SIZE

TARGETS = (
    "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu",
    "aarch64-apple-darwin",
)


def plan(version, tag):
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?", version):
        raise ValueError(f"Invalid release version: {version}")
    if tag and tag != "v" + version:
        raise ValueError(f"Expected tag v{version}, got {tag}")
    return "stable" if tag and "-" not in version else "preview"


def verify_payload(path):
    # Builders mount the DMG, extract the MSI cabinet and run the AppImage.
    # Check format and integrity on the release host without executing uploads.
    if path.suffix == ".zip":
        expected = sorted(portable_files(catalog("dll")).values())
        with zipfile.ZipFile(path) as archive:
            if sorted(archive.namelist()) != expected or archive.testzip() is not None:
                raise ValueError(f"Incorrect portable payload: {path}")
        return
    with path.open("rb") as stream:
        if path.suffix == ".msi" and stream.read(8) == bytes.fromhex("D0CF11E0A1B11AE1"):
            return
        if path.suffix == ".dmg" and path.stat().st_size >= 512:
            stream.seek(-512, os.SEEK_END)
            if stream.read(4) == b"koly":
                return
        if path.suffix == ".AppImage":
            runtime = stream.read(RUNTIME_SIZE)
            if hashlib.sha256(runtime).hexdigest() == RUNTIME_SHA256 and stream.read(4) == b"hsqs":
                return
    raise ValueError(f"Invalid native package: {path}")


def verify_assets(directory, version, channel, targets=TARGETS, reference=None, *, checksums=True, signed=False,
                  signed_metadata=None):
    names = {name for target in targets for name in filenames(target, version, channel)}
    expected = names | {name + ".sha256" for name in names} if checksums else names
    if signed:
        expected = expected | {name + ".sig" for name in names}
    if signed_metadata:
        expected = expected | {signed_metadata, signed_metadata + ".sig"}
    found = {file.name for file in directory.iterdir()}
    if expected != found:
        raise ValueError(f"Missing or unexpected release assets: {expected ^ found}")
    if signed_metadata:
        from signing import verify_signature
        verify_signature(directory / signed_metadata)
    for name in names:
        sha = digest(directory / name)
        if checksums:
            recorded = (directory / (name + ".sha256")).read_text("ascii").strip()
            if recorded.lower() != f"{sha}  {name}".lower() or not recorded.endswith("  " + name):
                raise ValueError(f"Invalid checksum for {name}")
        verify_payload(directory / name)
        if signed:
            from signing import verify_signature
            verify_signature(directory / name)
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
