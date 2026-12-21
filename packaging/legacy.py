# /// script
# requires-python = ">=3.11.4"
# dependencies = []
# ///
"""Adapt only the temporary packager for tags that predate uv."""
from pathlib import Path
import sys

from native import ensure_wix


def prepare(tree, target, version):
    if version not in ("0.4.0", "0.4.1", "0.4.2"):
        return
    script = tree / "packaging/native.py"
    if sys.platform == "win32":
        wix, _ = ensure_wix(target)
        if wix.parent == target / "release/wix":
            # The old installer locates both the executable and its extensions here.
            script.write_bytes(script.read_bytes().replace(
                b'scratch.parent / "wix/wix.exe"', b'scratch.parent / "release/wix/wix.exe"', 1))
    elif sys.platform == "darwin" and version in ("0.4.1", "0.4.2"):
        # Use the same DMG dependencies as the current packaging entry point.
        build = tree / "packaging/build.py"
        original = build.read_bytes()
        if b"# /// script" in original:
            return
        current = Path(__file__).with_name("build.py").read_text(encoding="utf-8")
        header = current.split("\n# ///\n", 1)[0] + "\n# ///\n"
        build.write_bytes(header.encode() + original)
        if version == "0.4.1":
            # Hiding the signed .app extension adds FinderInfo and invalidates the signature.
            script.write_bytes(script.read_bytes().replace(b', "hide_extensions": [app.name]', b"", 1))


if __name__ == "__main__":
    prepare(Path.cwd(), Path.cwd() / "target", sys.argv[1])
