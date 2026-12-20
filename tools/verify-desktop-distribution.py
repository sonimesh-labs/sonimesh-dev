#!/usr/bin/env python3
"""Validate a desktop distribution before promoting its Actions artifact."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import tempfile
import unittest

PLATFORMS = {
    "windows-x64": ("x86_64-pc-windows-msvc", "-setup.exe", "-portable.zip"),
    "linux-x64": ("x86_64-unknown-linux-gnu", ".deb", "-portable.tar.gz"),
    "macos-arm64": ("aarch64-apple-darwin", ".dmg", "-portable.tar.gz"),
}
VERSION_PATTERN = re.compile(
    r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
)


def verify(directory: Path, commit: str, platform: str):
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("Invalid expected source commit")
    info = json.loads((directory / "BUILD-INFO.json").read_text(encoding="utf-8"))
    if info.get("commit") != commit or info.get("workingTreeDirty") is not False:
        raise ValueError("Distribution source does not match the clean CI checkout")
    if info.get("schemaVersion") != 1 or info.get("distribution") != "controlled-lab":
        raise ValueError("Unexpected distribution metadata")
    target, installer, archive = PLATFORMS[platform]
    version = info.get("version", "")
    if info.get("target") != target or not VERSION_PATTERN.fullmatch(version):
        raise ValueError("Unexpected distribution platform or version")
    stem = f"SoniMesh-{version}-lab-{commit[:7]}-{platform}"
    expected = {"BUILD-INFO.json", "README.txt", stem + installer, stem + archive}
    seen = set()
    for line in (directory / "SHA256SUMS").read_text(encoding="ascii").splitlines():
        match = re.fullmatch(r"([0-9a-f]{64})  ([A-Za-z0-9_.-]+)", line)
        if not match or match[2] in seen or match[2] in {".", "..", "SHA256SUMS"}:
            raise ValueError("Invalid checksum entry")
        digest, name = match.groups()
        file = directory / name
        if file.is_symlink() or not file.is_file() or file.stat().st_size == 0:
            raise ValueError("Missing distribution file")
        with file.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise ValueError("Distribution checksum mismatch")
        seen.add(name)
    files = {file.name for file in directory.iterdir()}
    if seen != expected or files != expected | {"SHA256SUMS"}:
        raise ValueError("Unexpected distribution file set")


class DistributionTests(unittest.TestCase):
    def test_checksum_and_source_fail_closed(self):
        commit = "1" * 40
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "BUILD-INFO.json").write_text(json.dumps({"schemaVersion": 1, "commit": commit,
                "workingTreeDirty": False, "distribution": "controlled-lab",
                "version": "0.1.0-alpha.2", "target": "x86_64-pc-windows-msvc"}), encoding="utf-8")
            portable = "SoniMesh-0.1.0-alpha.2-lab-1111111-windows-x64-portable.zip"
            for name in ("README.txt", "SoniMesh-0.1.0-alpha.2-lab-1111111-windows-x64-setup.exe", portable):
                (directory / name).write_bytes(b"fixture")
            sums = "".join(f"{hashlib.sha256(file.read_bytes()).hexdigest()}  {file.name}\n" for file in sorted(directory.iterdir()))
            (directory / "SHA256SUMS").write_text(sums, encoding="ascii")
            verify(directory, commit, "windows-x64")
            with self.assertRaisesRegex(ValueError, "platform"):
                verify(directory, commit, "linux-x64")
            with self.assertRaisesRegex(ValueError, "source"):
                verify(directory, "2" * 40, "windows-x64")
            (directory / portable).write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "checksum"):
                verify(directory, commit, "windows-x64")
            (directory / portable).write_bytes(b"fixture")
            (directory / "SHA256SUMS").write_text(sums + "0" * 64 + "  ../outside\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "entry"):
                verify(directory, commit, "windows-x64")
            (directory / "SHA256SUMS").write_text(sums, encoding="ascii")
            (directory / "extra").write_text("unexpected")
            with self.assertRaisesRegex(ValueError, "file set"):
                verify(directory, commit, "windows-x64")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--path", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--platform", choices=PLATFORMS)
    args = parser.parse_args()
    if args.self_test:
        unittest.main(argv=[__file__])
    elif args.path and args.commit and args.platform:
        verify(args.path, args.commit, args.platform)
        print("Desktop distribution: ok")
    else:
        parser.error("Provide --path, --commit and --platform, or --self-test")
