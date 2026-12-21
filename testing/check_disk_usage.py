# /// script
# requires-python = ">=3.11.4"
# dependencies = []
# ///
"""Compare Itinavis logical totals with an independent walk of a local Unix tree."""

import argparse
import json
import os
import stat
import subprocess


def reference(root):
    seen = set()
    pending = [root]
    sizes = {"bytes": 0, "files": 0, "folders": 0}
    aliases = skipped = 0
    while pending:
        path = pending.pop()
        try:
            info = os.lstat(path)
            if not stat.S_ISDIR(info.st_mode):
                continue
            identity = (info.st_dev, info.st_ino)
            if identity in seen:
                aliases += 1
                continue
            seen.add(identity)
            with os.scandir(path) as entries:
                sizes["folders"] += 1
                for entry in entries:
                    try:
                        meta = entry.stat(follow_symlinks=False)
                    except OSError:
                        skipped += 1
                        continue
                    if stat.S_ISDIR(meta.st_mode):
                        pending.append(entry.path)
                    elif stat.S_ISREG(meta.st_mode):
                        sizes["files"] += 1
                        sizes["bytes"] += meta.st_size
                    elif not stat.S_ISLNK(meta.st_mode):
                        skipped += 1
        except OSError:
            if path == root:
                raise
            skipped += 1
    print(f"Reference {sizes}, aliases {aliases}, skipped {skipped}")
    return sizes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=os.path.abspath)
    parser.add_argument("--cli", default="target/debug/itinavis-cli")
    args = parser.parse_args()
    result = subprocess.run(
        [args.cli, "analyze", args.root, "--depth", "0"], stdout=subprocess.PIPE
    )
    # Exit 7 also reports useful totals when some entries were inaccessible.
    if result.returncode not in (0, 7):
        raise SystemExit(result.stdout.decode(errors="replace") or result.returncode)
    report = json.loads(result.stdout)["roots"][0]
    if "error" in report:
        raise SystemExit(report["error"])
    actual = {key: report[key] for key in ("bytes", "files", "folders")}
    print(f"Itinavis  {actual}, skipped {report['skipped']}", flush=True)
    if actual != reference(args.root):
        raise SystemExit("Totals differ. Check for changes between scans and access errors.")


if __name__ == "__main__":
    main()
