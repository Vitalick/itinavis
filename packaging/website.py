"""Prepare the static /updates/ tree locally. No hosting credentials required."""
import json
import os
from pathlib import Path
import re
import shutil
import tempfile

from install import digest
from native import filenames
from release import TARGETS, verify_assets
from signing import sign_packages

INDEX = "index.json"
STABLE = re.compile(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)")


def packages(version):
    return [name for target in TARGETS for name in filenames(target, version, "stable")]


def entry(folder):
    version = folder.name.removeprefix("v")
    if folder.is_symlink() or not folder.is_dir() or folder.name != f"v{version}" or not STABLE.fullmatch(version):
        raise ValueError(f"Expected a stable version folder: {folder}")
    if any(path.is_symlink() for path in folder.iterdir()):
        raise ValueError(f"Unexpected symlink in {folder}")
    verify_assets(folder, version, "stable", checksums=False, signed=True)
    assets = [{"name": name, "size": (folder / name).stat().st_size, "sha256": digest(folder / name)}
              for name in packages(version)]
    return {"version": version, "assets": assets}


def prepare(source, version, root):
    if not STABLE.fullmatch(version):
        raise ValueError("Only stable releases can be staged for the website")
    root.mkdir(exist_ok=True, parents=True)
    destination = root / f"v{version}"
    with tempfile.TemporaryDirectory(dir=root.parent) as tmp:
        stage = Path(tmp) / destination.name
        stage.mkdir()
        for name in packages(version):
            shutil.copyfile(source / name, stage / name)
        verify_assets(stage, version, "stable", checksums=False)
        sign_packages([stage / name for name in packages(version)])
        current = entry(stage)
        versions = [current]
        for folder in root.iterdir():
            if folder.name in (INDEX, INDEX + ".sig"):
                continue
            existing = entry(folder)
            if folder != destination:
                versions.append(existing)
            elif existing != current:
                raise ValueError(f"Already staged with different bytes: {destination.name}")
        versions.sort(key=lambda item: tuple(map(int, item["version"].split("."))), reverse=True)
        index = Path(tmp) / INDEX
        index.write_bytes(json.dumps({"schema": 1, "versions": versions}, indent=2).encode("utf-8") + b"\n")
        if index.stat().st_size > 2 * 1024 * 1024:
            raise ValueError("Index exceeds the 2 MiB limit in the update client")
        sign_packages([index])
        if not destination.exists():
            stage.rename(destination)
        for name in (INDEX + ".sig", INDEX):
            os.replace(Path(tmp) / name, root / name)
    return root
