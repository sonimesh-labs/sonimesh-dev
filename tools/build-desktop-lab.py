#!/usr/bin/env python3
"""Build native desktop lab binaries with the checked-in Tauri CLI."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
UI = ROOT / "apps/desktop-ui"
SHELL = UI / "src-tauri"


def run(command, cwd=ROOT, env=None):
    subprocess.run(command, cwd=cwd, env=env, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", action="store_true", help="Bundle already built binaries")
    parser.add_argument("--dev-listener", action="store_true", help="Build only the debug playback listener")
    args = parser.parse_args()
    env = os.environ.copy()
    env["CMAKE_POLICY_VERSION_MINIMUM"] = "3.5"
    env["RUSTUP_TOOLCHAIN"] = "1.88.0"
    if args.dev_listener:
        run(["cargo", "+1.88.0", "build", "--locked", "--target-dir", str(ROOT / "target"),
             "-p", "opus-codec-prototype", "--bin", "paired-audio-lab", "--features", "playback"], env=env)
        return
    version = subprocess.check_output(["rustc", "+1.88.0", "-vV"], text=True)
    target = next(line.removeprefix("host: ") for line in version.splitlines() if line.startswith("host: "))
    platforms = {
        "x86_64-pc-windows-msvc": "nsis",
        "x86_64-unknown-linux-gnu": "deb",
        "aarch64-apple-darwin": "app,dmg",
    }
    if target not in platforms:
        parser.error(f"Unsupported desktop build host: {target}")
    npm = "npm.cmd" if sys.platform == "win32" else "npm"
    npx = "npx.cmd" if sys.platform == "win32" else "npx"
    extension = ".exe" if sys.platform == "win32" else ""
    config = "src-tauri/tauri.distribution.conf.json"
    if args.bundle:
        run([npx, "--no-install", "tauri", "bundle", "--ci", "--no-binary-patching", "--config", config,
             "--bundles", platforms[target]], UI, env)
        return
    run([npm, "run", "build"], UI, env)
    run(["cargo", "+1.88.0", "build", "--locked", "--release", "--target-dir", str(ROOT / "target"),
         "-p", "opus-codec-prototype", "--bin", "paired-audio-lab", "--features", "playback"], env=env)
    sidecars = SHELL / "binaries"
    sidecars.mkdir(exist_ok=True)
    shutil.copy2(ROOT / f"target/release/paired-audio-lab{extension}", sidecars / f"paired-audio-lab-{target}{extension}")
    run([npx, "--no-install", "tauri", "build", "--ci", "--no-bundle", "--config", config,
         "--", "--locked"], UI, env)
    print(json.dumps({"target": target, "shell": str(SHELL / f"target/release/sonimesh-desktop-shell{extension}")}))


if __name__ == "__main__":
    main()
