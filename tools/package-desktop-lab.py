#!/usr/bin/env python3
"""Collect native desktop installers and a portable archive with source metadata."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
SHELL = ROOT / "apps/desktop-ui/src-tauri"
VERSION_PATTERN = re.compile(
    r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
)


def distribution_version(base_version: str) -> str:
    version = os.environ.get("SONIMESH_BUILD_VERSION", "").strip() or base_version
    if not VERSION_PATTERN.fullmatch(version):
        raise ValueError(f"Invalid distribution version: {version!r}")
    return version


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists():
        parser.error("Output directory already exists")
    target_info = subprocess.check_output(["rustc", "+1.88.0", "-vV"], text=True)
    target = next(line[6:] for line in target_info.splitlines() if line.startswith("host: "))
    platforms = {
        "x86_64-pc-windows-msvc": ("windows-x64", "nsis/*-setup.exe"),
        "x86_64-unknown-linux-gnu": ("linux-x64", "deb/*.deb"),
        "aarch64-apple-darwin": ("macos-arm64", "dmg/*.dmg"),
    }
    platform, pattern = platforms[target]
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    dirty = bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip())
    base_version = json.loads((SHELL / "tauri.conf.json").read_text(encoding="utf-8"))["version"]
    try:
        version = distribution_version(base_version)
    except ValueError as error:
        parser.error(str(error))
    stem = f"SoniMesh-{version}-lab-{commit[:7]}-{platform}"
    bundles = list((SHELL / "target/release/bundle").glob(pattern))
    if len(bundles) != 1 or bundles[0].stat().st_size == 0:
        parser.error(f"Expected one nonempty installer matching {pattern}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="sonimesh-distribution-", dir=output.parent) as temporary:
        stage = Path(temporary)
        artifacts = stage / "artifacts"
        artifacts.mkdir()
        portable = stage / stem
        portable.mkdir()
        metadata = {
            "schemaVersion": 1, "version": version, "commit": commit,
            "workingTreeDirty": dirty, "target": target, "distribution": "controlled-lab",
            "packagedAtUtc": datetime.now(timezone.utc).isoformat(),
        }
        (portable / "BUILD-INFO.json").write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf-8")
        (portable / "README.txt").write_text(
            "SoniMesh experimental desktop receiver\n\n"
            "Use only on a controlled test network: this build uses a public test identity.\n"
            "This is not a signed production release or proof of audible playback.\n"
            "Install the Android sender APK separately, then scan or paste the desktop invitation.\n"
            "Keep the listener beside the desktop executable. Stop sharing before closing the app.\n"
            "Windows requires Windows 11 and WebView2. Bluetooth reception is Windows-only.\n"
            "Linux requires the Debian/Ubuntu WebKitGTK 4.1 and ALSA runtime dependencies;\n"
            "prefer the .deb installer to resolve them. macOS requires macOS 12 or newer.\n"
            "Linux and macOS are experimental builds without physical playback validation.\n",
            encoding="utf-8",
        )
        if platform == "macos-arm64":
            app = SHELL / "target/release/bundle/macos/SoniMesh.app"
            for binary in ("sonimesh-desktop-shell", "paired-audio-lab"):
                if not (app / "Contents/MacOS" / binary).is_file():
                    raise ValueError(f"App bundle missing {binary}")
            shutil.copytree(app, portable / "SoniMesh.app", symlinks=True)
        else:
            extension = ".exe" if platform.startswith("windows") else ""
            shutil.copy2(SHELL / f"target/release/sonimesh-desktop-shell{extension}", portable)
            shutil.copy2(ROOT / f"target/release/paired-audio-lab{extension}", portable)
        if platform.startswith("windows"):
            with zipfile.ZipFile(artifacts / f"{stem}-portable.zip", "w", zipfile.ZIP_DEFLATED) as archive:
                for file in sorted(portable.iterdir()):
                    archive.write(file, f"{stem}/{file.name}")
        else:
            with tarfile.open(artifacts / f"{stem}-portable.tar.gz", "w:gz") as archive:
                archive.add(portable, arcname=stem)
        installer_suffix = "-setup.exe" if platform.startswith("windows") else bundles[0].suffix
        shutil.copy2(bundles[0], artifacts / f"{stem}{installer_suffix}")
        shutil.copy2(portable / "BUILD-INFO.json", artifacts)
        shutil.copy2(portable / "README.txt", artifacts)
        hashes = []
        for file in sorted(artifacts.iterdir()):
            with file.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            hashes.append(f"{digest}  {file.name}\n")
        (artifacts / "SHA256SUMS").write_text("".join(hashes), encoding="ascii")
        artifacts.rename(output)
    print(output)


if __name__ == "__main__":
    main()
