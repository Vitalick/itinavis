# /// script
# requires-python = ">=3.11.4"
# dependencies = ["cryptography>=45,<50"]
# ///
"""Build, transfer, verify and publish one tagged Itinavis release."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile

import legacy
import signing
import website
from build import ROOT, host, output
from native import ensure_wix, filenames
from release import TARGETS, plan, verify_assets

WINDOWS, LINUX, MACOS = TARGETS
PLATFORMS = {"windows": WINDOWS, "linux": LINUX, "macos": MACOS}
RUNNERS = {"windows": "windows-2022", "linux": "ubuntu-24.04", "macos": "macos-15"}


def tag_info(tag):
    plan(tag.removeprefix("v"), tag)
    commit = output("git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}").strip()
    manifest = output("git", "show", f"{commit}:Cargo.toml")
    version = tomllib.loads(manifest)["workspace"]["package"]["version"]
    return commit, version, plan(version, tag)


def matrix(platform):
    return {"include": [{"os": RUNNERS[name], "target": target}
                        for name, target in PLATFORMS.items() if platform in ("all", name)]}


def assets(target, version, channel):
    return [asset for name in filenames(target, version, channel) for asset in (name, name + ".sha256")]


def release_packages(directory, version, channel):
    return sorted(directory / name for target in TARGETS for name in filenames(target, version, channel))


def bundle(path, source, commit, version, channel, target):
    # One file per machine. Never transfer a whole target/ or packages/ directory.
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        stage = Path(tmp)
        for name in assets(target, version, channel):
            shutil.copyfile(source / name, stage / name)
        verify_assets(stage, version, channel, [target])
        with zipfile.ZipFile(stage / "bundle.zip", "w") as archive:
            archive.writestr("commit", commit)
            for name in assets(target, version, channel):
                archive.write(stage / name, name)
        os.replace(stage / "bundle.zip", path)
    print(path)


def collect(path, dest, commit, version, channel, target):
    names = assets(target, version, channel)
    with zipfile.ZipFile(path) as archive:
        if sorted(archive.namelist()) != sorted(["commit", *names]) or archive.read("commit") != commit.encode():
            raise ValueError(f"Wrong release, platform or commit in {path}")
        for name in names:
            with archive.open(name) as src, (dest / name).open("xb") as dst:
                shutil.copyfileobj(src, dst)


def build(out, commit, version, channel, platform):
    targets = [WINDOWS, LINUX] if platform == "windows-linux" else [PLATFORMS[platform]]
    # Only the tagged tree is passed to the build, including the Docker context.
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        tree = Path(tmp) / "src"
        with (Path(tmp) / "src.tar").open("wb") as stream:
            subprocess.run(["git", "archive", commit], cwd=ROOT, stdout=stream, check=True)
        with tarfile.open(stream.name) as archive:
            archive.extractall(tree, filter="data")
        for target in targets:
            if target == LINUX and (platform == "windows-linux" or sys.platform != "linux"):
                packages = Path(tmp) / "linux"
                subprocess.run([
                    "docker", "buildx", "build", "--platform", "linux/amd64", "-f", "-",
                    "--output", "type=local,dest=linux", "--build-arg", f"CHANNEL={channel}",
                    "--build-arg", f"VERSION={version}", str(tree),
                ], cwd=tmp, input=(ROOT / "packaging/linux.Dockerfile").read_bytes(), check=True)
            else:
                if host() != target:
                    raise ValueError(f"Use a native {target} host")
                env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target"), CARGO_INCREMENTAL="0")
                if target == WINDOWS:
                    ensure_wix(ROOT / "target")
                    env["DOTNET_ROLL_FORWARD"] = "Major"
                packages = ROOT / "target/packages"
                script = ["uv", "run", "packaging/build.py"]
                for cmd in [
                    ["cargo", "fetch", "--locked", "--target", target],
                    ["cargo", "build", "--locked", "--release", "-p", "itinavis-ui", "-p", "itinavis-cli"],
                    [*script, "plugins", "--release"],
                ]:
                    subprocess.run(cmd, cwd=tree, env=env, check=True)
                legacy.prepare(tree, ROOT / "target", version)
                subprocess.run([*script, "package", "--channel", channel],
                               cwd=tree, env=env, check=True)
            bundle(out / f"v{version}-{target}.zip", packages, commit, version, channel, target)


def publish(directory, commit, version, channel):
    tag = "v" + version
    # Resolve the tag on the same repository used by gh release, including annotated tags.
    def check_remote():
        sha = output("gh", "api", f"repos/{{owner}}/{{repo}}/git/ref/tags/{tag}", "--jq", ".object.sha").strip()
        if sha != output("git", "rev-parse", f"refs/tags/{tag}").strip() or tag_info(tag)[0] != commit:
            raise ValueError(f"Remote {tag} differs from {commit}")

    def release(*args):
        subprocess.run(["gh", "release", *args], check=True, cwd=ROOT)

    check_remote()
    packages = release_packages(directory, version, channel)
    try:
        draft = output("gh", "release", "view", tag, "--json", "isDraft", "--jq", ".isDraft").strip()
    except subprocess.CalledProcessError:
        annotated = output("git", "cat-file", "-t", f"refs/tags/{tag}").strip() == "tag"
        draft = None
    else:
        if draft != "true":
            raise ValueError(f"{tag} is already published")
    signing.sign_packages(packages)
    files = [file for path in packages for file in (path, signing.signature_path(path))]
    if draft:
        release("upload", tag, "--clobber", *files)
    else:
        release("create", tag, "--verify-tag", "--draft", "--title", f"Itinavis {version}",
                "--notes-from-tag" if annotated else "--generate-notes", *files)
    with tempfile.TemporaryDirectory() as tmp:
        release("download", tag, "--dir", tmp)
        verify_assets(Path(tmp), version, channel, reference=directory, checksums=False, signed=True)
    print(f"Verified {len(packages)} update signatures and matched all {len(files)} GitHub draft files")
    check_remote()
    flags = ["--prerelease", "--latest=false"] if channel == "preview" else ["--prerelease=false", "--latest"]
    release("edit", tag, "--draft=false", *flags)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ["build", "plan", "verify", "publish", "website"]:
        sub = commands.add_parser(command)
        sub.add_argument("tag")
        if command == "build":
            sub.add_argument("--platform", choices=[*PLATFORMS, "windows-linux"], required=True)
        elif command == "plan":
            sub.add_argument("--platform", choices=["all", *PLATFORMS], default="all")
        else:
            sub.add_argument("--commit", help="Expected commit from the CI plan")
            source = sub.add_mutually_exclusive_group()
            source.add_argument("--macos", type=Path, help="Transferred macOS bundle")
            source.add_argument("--packages", type=Path, help="Raw CI packages verified by the artifact download step")
            if command == "verify":
                source.add_argument("--signed-packages", type=Path,
                                    help="Check all packages and .sig files using only the public key")
    args = parser.parse_args()
    commit, version, channel = tag_info(args.tag)
    if args.command == "plan":
        values = (f"version={version}\nchannel={channel}\ncommit={commit}\n"
                  f"matrix={json.dumps(matrix(args.platform))}")
        print(values)
        if os.getenv("GITHUB_OUTPUT"):
            with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
                print(values, file=file)
        return
    if args.command in ("verify", "publish", "website") and args.commit and args.commit != commit:
        raise ValueError("The tag moved after the build started")
    if args.command == "verify" and args.signed_packages:
        verify_assets(args.signed_packages, version, channel, checksums=False, signed=True)
        print(f"Verified existing update signatures for {args.tag}")
        return
    out = ROOT / "target/releases" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    if args.command == "build":
        build(out, commit, version, channel, args.platform)
        return
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        directory = args.packages or Path(tmp)
        if not args.packages:
            for target in TARGETS:
                path = args.macos if target == MACOS and args.macos else out / f"{args.tag}-{target}.zip"
                collect(path, directory, commit, version, channel, target)
        verify_assets(directory, version, channel, checksums=not args.packages)
        if args.command == "verify":
            packages = release_packages(directory, version, channel)
            signing.sign_packages(packages, signature_dir=Path(tmp))
            print(f"Created and verified {len(packages)} update signatures in temporary storage")
        print(f"Verified {args.tag} ({commit}) for {', '.join(PLATFORMS)}")
        if args.command == "publish":
            publish(directory, commit, version, channel)
        elif args.command == "website":
            body = output("git", "for-each-ref", "--format=%(contents:body)", f"refs/tags/{args.tag}")
            print(website.prepare(directory, version, ROOT / "target/releases/updates", website.release_notes(body)))


if __name__ == "__main__":
    main()
