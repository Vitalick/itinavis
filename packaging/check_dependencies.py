# /// script
# requires-python = ">=3.11.4"
# dependencies = []
# ///
"""Check the host and provider dependency boundaries."""
import argparse
import re
from build import catalog, extension, host, output


def dependencies(package, *extra):
    graph = output("cargo", "tree", "--locked", "-p", package, "--edges", "normal",
                   "--prefix", "none", "--format", "{p}", *extra)
    return {line.split()[0] for line in graph.splitlines() if line.strip()}


def consumers(package, dependency):
    return dependencies(package, "--invert", dependency, "--depth", "1") - {dependency}


def check(package, blocked, required, *args):
    names = dependencies(package, *args)
    if package == "itinavis-ui" and "ssh-key" in names:
        # The public key assistant reads .pub files locally. The SSH engine stays in its plugin.
        features = output("cargo", "tree", "--locked", "-p", package, "--edges", "normal",
                          "--invert", "ssh-key", "--depth", "0", "--prefix", "none", "--format", "{f}")
        if features.strip() == "alloc,ecdsa" and consumers(package, "ssh-key") == {package}:
            blocked = blocked - {"ssh-key"}
    # Workspace protection uses ring independently of the shared TLS service.
    if "ring" in blocked and "ring" in names and consumers(package, "ring") == {"itinavis-config"}:
        blocked = blocked - {"ring"}
    invalid = {name for name in names if name in blocked or
               (name != package and re.fullmatch("itinavis-.*-plugin", name))}
    missing = (required | {package}) - names
    if missing or invalid:
        raise ValueError(f"{package}: missing {missing}, unexpected {invalid}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="Expected native Rust host triple")
    args = parser.parse_args()
    platform = host()
    if args.target and args.target != platform:
        parser.error(f"Expected {args.target}, found {platform}")
    engines = {"itinavis-ssh", "russh", "russh-sftp", "ssh-key", "itinavis-s3", "aws-sigv4",
               "aws-credential-types", "rusqlite", "libsqlite3-sys", "itinavis-compat",
               "oxc_codegen", "oxc_parser", "malva"}
    for package in ("itinavis-ui", "itinavis-cli"):
        check(package, engines | {"pulldown-cmark", "yaml-rust"}, {"itinavis-network-tls", "ring", "rustls"})
    check("itinavis-viewer", {"image", "windows", "pulldown-cmark", "yaml-rust", "serde_json",
                              "toml_edit", "csv", "malva", "oxc_parser", "resvg"}, set(), "--depth", "1")
    required = {
        "ssh": {"itinavis-ssh", "russh", "ssh-key"},
        "sftp": {"russh-sftp"},
        "s3": {"itinavis-s3", "aws-sigv4", "aws-credential-types", "itinavis-network-sdk"},
        "sql": {"rusqlite", "libsqlite3-sys"},
        "ftp": {"itinavis-tls-sdk"},
        "network": {"hyper", "itinavis-network-sdk", "itinavis-tls-sdk"},
        "webdav": {"itinavis-network-sdk"},
        "yaml": {"yaml-rust"}, "markdown": {"pulldown-cmark"}, "toml": {"toml_edit"},
        "image": {"image"}, "table": {"csv"}, "svg": {"resvg"},
        "web": {"oxc_parser", "oxc_codegen", "malva"}, "compat": {"itinavis-compat"},
    }
    for key in catalog(extension(platform)):
        allowed = required.get(key, set())
        blocked = (engines - allowed) | {"itinavis-network-tls", "gpui", "gpui-kit", "gpui-fast", "gpui-component"}
        if key != "network":
            blocked.update(("hyper", "hyper-util"))
        if key in {"s3", "ftp", "webdav", "http", "network"}:
            blocked.update(("rustls", "ring", "hyper-rustls", "tokio-rustls"))
        check(f"itinavis-{key}-plugin", blocked, allowed)


if __name__ == "__main__":
    main()
