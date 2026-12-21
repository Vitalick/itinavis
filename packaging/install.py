#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11.4"
# dependencies = []
# ///
"""Per-user installer for staged Unix builds and migration tests."""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import sys
import tempfile

MAC_APP = "Itinavis.app"
MARKER = ".itinavis-install"
MAC_BIN = MAC_APP + "/Contents/MacOS/"


def digest(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Expected a regular file: {path}")
    sha = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(chunk)
    return sha.hexdigest()


def resolve(modules, ids):
    """Dependency order is also the order in which modules are staged."""
    selected, visiting = [], set()

    def add(key):
        if key in selected:
            return
        if key in visiting or key not in modules:
            raise ValueError(f"Unknown or circular dependency: {key}")
        visiting.add(key)
        for other in modules[key]["requires"]:
            add(other)
        visiting.remove(key)
        selected.append(key)

    for key in ids:
        add(key)
    return selected


def regular(root, name):
    parts = PurePosixPath(name).parts
    if not parts or name.startswith("/") or ".." in parts or "\\" in name or ":" in name:
        raise ValueError(f"Invalid path: {name}")
    path = root
    for part in parts:
        path = path / part
        if path.is_symlink():
            raise ValueError(f"Refusing a symbolic link: {path}")
    if path.exists() and not path.is_file():
        raise ValueError(f"Expected a file: {path}")
    return path


def verify(package):
    sums = {}
    manifest = regular(package, "SHA256SUMS")
    for line in manifest.read_text("ascii").splitlines():
        sha, name = line.split("  ", 1)
        if name in sums or digest(regular(package, name)) != sha.lower():
            raise ValueError(f"Checksum mismatch: {name}")
        sums[name] = sha.lower()
    if not {"install.py", "plugins.json", "LICENSE", "ThirdPartyNotices.txt"} <= sums.keys():
        raise ValueError("Incomplete package")
    return sums


def choose(modules, existing, changed, fresh):
    ids = list(sorted(modules))
    selected = set(ids) if fresh else set(existing)
    while True:
        print("\nPlugins to install or update")
        for i, key in enumerate(ids, 1):
            status = "update" if key in changed else "installed" if key in existing else ""
            print(f"  {i:2}  [{'x' if key in selected else ' '}] {key:14} {status}")
        print("Required plugins are included. Unchecked plugins stay as they are.")
        cmd = input("Toggle numbers, all, none, q to cancel, Enter to install: ").strip().lower()
        if not cmd:
            return selected
        if cmd == "q":
            raise SystemExit("Cancelled")
        if cmd in ("all", "none"):
            selected = set(ids) if cmd == "all" else set()
            continue
        numbers = cmd.replace(",", " ").split()
        if all(n.isdecimal() and 1 <= int(n) <= len(ids) for n in numbers):
            selected ^= {ids[int(n) - 1] for n in numbers}


def apply(destination, files, marker):
    """Stage verified sources before replacing anything. Keep existing files for rollback."""
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination, prefix=".install-") as work:
        staging = Path(work)
        staged = []
        for i, (src, target, sha) in enumerate(files):
            if target.is_file() and digest(target) == sha and (
                    not src.stat().st_mode & 0o111 or target.stat().st_mode & 0o111):
                continue
            candidate = staging / str(i)
            shutil.copy2(src, candidate)
            if digest(candidate) != sha:
                raise ValueError(f"Changed during install: {src}")
            staged.append((candidate, target))
        if not marker.exists():
            (staging / "marker").write_text("Itinavis v1\n", encoding="ascii")
            staged.append((staging / "marker", marker))
        replaced = []
        try:
            for candidate, target in staged:
                target.parent.mkdir(parents=True, exist_ok=True)
                previous = None
                if target.exists():
                    previous = candidate.with_suffix(".old")
                    shutil.copy2(target, previous)
                os.replace(candidate, target)
                replaced.append((target, previous))
        except BaseException:
            for target, previous in reversed(replaced):
                if previous is None:
                    target.unlink()
                else:
                    os.replace(previous, target)
            raise


def install(package, destination, selection=None, core=False, everything=False, dry=False):
    if destination.is_symlink() or package.resolve() == destination.resolve():
        raise ValueError(f"Choose a separate, unlinked directory: {destination}")
    sums = verify(package)
    catalog = json.loads((package / "plugins.json").read_text("utf-8"))
    modules = catalog["modules"]
    mac = catalog["target"].endswith("-apple-darwin")
    prefix = MAC_BIN if mac else ""
    if not {prefix + "itinavis-ui", prefix + "itinavis-cli"} <= sums.keys():
        raise ValueError("Missing Itinavis executables")
    marker = regular(destination, "Contents/Resources/" + MARKER if mac else MARKER)
    fresh = not marker.is_file()
    if fresh and destination.exists() and any(destination.iterdir()):
        raise ValueError(f"Unmanaged installation: {destination}")
    if not fresh and marker.read_text("ascii").strip() != "Itinavis v1":
        raise ValueError("Invalid installation marker")

    def mapped(name):
        if not mac:
            return name
        if name.startswith(MAC_APP + "/"):
            return name[len(MAC_APP) + 1:]
        return "Contents/Resources/" + name

    existing, changed, paths = set(), set(), {}
    for key, module in modules.items():
        filename = module["file"]
        if not re.fullmatch(r"[a-z]+-[a-z0-9-]+\.(so|dylib)", filename):
            raise ValueError(f"Invalid plugin file: {filename}")
        name = prefix + "plugins/" + filename
        if name not in sums or name in paths:
            raise ValueError(f"Missing or duplicate payload: {name}")
        paths[name] = key
        path = regular(destination, mapped(name))
        if path.exists():
            existing.add(key)
            if digest(path) != sums[name]:
                changed.add(key)
    if core or not modules and selection is None:
        requested = set()
    elif everything:
        requested = set(modules)
    elif selection is not None:
        requested = set(selection) | changed
    else:
        requested = choose(modules, existing, changed, fresh)
    selected = resolve(modules, sorted(requested))
    print("Selected plugins:", ", ".join(selected) or "(none)")
    files = []
    for name, sha in sums.items():
        if name in paths and paths[name] not in selected:
            continue
        if name.startswith(prefix + "plugins/") and name not in paths:
            raise ValueError(f"Unlisted plugin: {name}")
        files.append((package / name, regular(destination, mapped(name)), sha))
    if not dry:
        apply(destination, files, marker)
    return selected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    default = Path.home() / ("Applications/Itinavis.app" if sys.platform == "darwin" else ".local/opt/itinavis")
    parser.add_argument("--destination", type=Path, default=default)
    parser.add_argument("--dry-run", action="store_true")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--plugins", help="Comma-separated IDs. Also update installed modules whose hashes differ.")
    group.add_argument("--all", action="store_true", help="Include every bundled plugin")
    group.add_argument("--core-only", action="store_true", help="Leave all plugins alone")
    args = parser.parse_args()
    selection = None if args.plugins is None else [s.strip() for s in args.plugins.split(",")]
    print("Destination:", args.destination)
    install(Path(__file__).resolve().parent, args.destination, selection, args.core_only, args.all, args.dry_run)
    if not args.dry_run:
        print("Installed in", args.destination)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError) as err:
        sys.exit(f"Installation failed: {err}")
