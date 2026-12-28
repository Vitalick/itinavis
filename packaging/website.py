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
METADATA = "metadata.json"
MAX_JSON = 2 * 1024 * 1024
STABLE = re.compile(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)")


def release_notes(body):
    """Read localized sections from both old and new annotated tags."""
    locales = {"Changes since": "en", "Изменения с": "ru", "自": "zh"}
    headings = list(re.finditer(r"^(" + "|".join(locales) + r") v[^\n]+\n-+\s*$", body, re.M))
    notes = {}
    for i, heading in enumerate(headings):
        language = locales[heading[1]]
        end = headings[i + 1].start() if i + 1 < len(headings) else len(body)
        notes[language] = body[heading.end():end].strip()
    return notes


def summary(version):
    return {"version": version, "branch": version.rsplit(".", 1)[0] + ".x"}


def write_signed(path, value):
    data = (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    if len(data) > MAX_JSON:
        raise ValueError(f"{path.name} exceeds the 2 MiB limit in the update client")
    path.write_bytes(data)
    sign_packages([path])


def packages(version):
    return [name for target in TARGETS for name in filenames(target, version, "stable")]


def assets(folder, version):
    return [{"name": name, "size": (folder / name).stat().st_size, "sha256": digest(folder / name)}
            for name in packages(version)]


def entry(folder):
    version = folder.name.removeprefix("v")
    if folder.is_symlink() or not folder.is_dir() or folder.name != f"v{version}" or not STABLE.fullmatch(version):
        raise ValueError(f"Expected a stable version folder: {folder}")
    if any(path.is_symlink() for path in folder.iterdir()):
        raise ValueError(f"Unexpected symlink in {folder}")
    verify_assets(folder, version, "stable", checksums=False, signed=True, signed_metadata=METADATA)
    path = folder / METADATA
    if path.stat().st_size > MAX_JSON:
        raise ValueError(f"Oversized metadata for {version}")
    metadata = json.loads(path.read_bytes())
    expected = {"schema": 1, **summary(version), "assets": assets(folder, version)}
    if any(metadata.get(k) != v for k, v in expected.items()):
        raise ValueError(f"Metadata does not match the release in {folder}")
    return metadata


def prepare(source, version, root, notes=None):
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
        write_signed(stage / METADATA, {"schema": 1, **summary(version), "notes": notes or {},
                                        "assets": assets(stage, version)})
        current = entry(stage)
        versions = [summary(version)]
        for folder in root.iterdir():
            if folder.name in (INDEX, INDEX + ".sig"):
                continue
            existing = entry(folder)
            if folder != destination:
                versions.append(summary(existing["version"]))
            elif existing != current:
                raise ValueError(f"Already staged with different bytes: {destination.name}")
        versions.sort(key=lambda item: tuple(map(int, item["version"].split("."))), reverse=True)
        index = Path(tmp) / INDEX
        write_signed(index, {"schema": 2, "versions": versions})
        if not destination.exists():
            stage.rename(destination)
        for name in (INDEX + ".sig", INDEX):
            os.replace(Path(tmp) / name, root / name)
    return root
