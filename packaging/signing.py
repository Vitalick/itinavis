# /// script
# requires-python = ">=3.11.4"
# dependencies = ["cryptography>=45,<50"]
# ///
"""Sign final release files on the publishing host only."""
import argparse
import base64
import os
from pathlib import Path

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey

from install import digest

PUBLIC = Path(__file__).with_name("update.pub")
PRIVATE = PUBLIC.parents[1] / "private/update.key"


def initialize():
    if PUBLIC.exists() or PRIVATE.exists():
        raise ValueError("An update key already exists")
    key = Ed25519PrivateKey.generate()
    PRIVATE.parent.mkdir(exist_ok=True)
    with os.fdopen(os.open(PRIVATE, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb") as file:
        file.write(base64.b64encode(key.private_bytes_raw()))
    with PUBLIC.open("xb") as file:
        file.write(key.public_key().public_bytes_raw())


def message(path):
    # Bind the version, channel, target and package kind as well as the bytes.
    return f"{digest(path)}  {path.name}\n".encode("ascii")


def signature_path(path, directory=None):
    return (directory or path.parent) / (path.name + ".sig")


def verify_signature(path, *, signature_dir=None):
    signature = signature_path(path, signature_dir).read_bytes()
    try:
        Ed25519PublicKey.from_public_bytes(PUBLIC.read_bytes()).verify(signature, message(path))
    except InvalidSignature as error:
        raise ValueError(f"Invalid update signature for {path.name}") from error


def sign_packages(packages, *, signature_dir=None):
    secret = os.environ.get("ITINAVIS_UPDATE_KEY")
    if not secret and not PRIVATE.is_file():
        raise ValueError("Set ITINAVIS_UPDATE_KEY on the release host")
    key = Ed25519PrivateKey.from_private_bytes(base64.b64decode(secret or PRIVATE.read_bytes(), validate=True))
    if key.public_key().public_bytes_raw() != PUBLIC.read_bytes():
        raise ValueError("Signing key does not match packaging/update.pub")
    for path in packages:
        signature_path(path, signature_dir).write_bytes(key.sign(message(path)))
        verify_signature(path, signature_dir=signature_dir)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["init", "sign", "verify"])
    parser.add_argument("packages", type=Path, nargs="*")
    args = parser.parse_args()
    if args.command == "init":
        initialize()
    elif not args.packages:
        parser.error("Provide at least one package")
    elif args.command == "sign":
        sign_packages(args.packages)
    else:
        for package in args.packages:
            verify_signature(package)
