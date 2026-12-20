# Build and checks

Run commands from the repository root unless a different directory is shown.
Use the checked-in lockfiles and Gradle wrapper.

## Prerequisites

- Rust 1.85 for the workspace; Rust 1.88 for the standalone desktop shell and
  the controlled-lab packaging script.
- CMake and a C/C++ toolchain for the native Opus prototype. With newer CMake,
  set `CMAKE_POLICY_VERSION_MINIMUM=3.5` for the bundled libopus build.
- Node.js 22.22.2 and npm for the desktop UI.
- Java 21, Android SDK platform 36, and Build Tools 35.0.0 for Android;
  the discovery experiment additionally uses platform 37.0.
- Windows 11 with WebView2 for the desktop shell and Windows playback.
- Python 3.12 for desktop build and packaging helpers.
- Linux x64: Ubuntu 24.04, a C/C++ toolchain, `pkg-config`, `libasound2-dev`,
  `libwebkit2gtk-4.1-dev`, `libappindicator3-dev`, `librsvg2-dev`, and `patchelf`.
- macOS: Apple Silicon, macOS 12+, and Xcode command line tools. CI builds on macOS 15.

Configure the Android SDK through your environment or ignored local settings.
Do not commit local paths, signing credentials, or keys.

## Build the local package

```powershell
rustup toolchain install 1.88.0
$env:CMAKE_POLICY_VERSION_MINIMUM = '3.5'
Push-Location apps/desktop-ui
npm ci
Pop-Location
.\tools\build-controlled-lab.ps1
```

The script prints a new directory under `target/controlled-lab/`. It contains
the desktop shell, playback listener, Android debug lab APK, and instructions.
This is a controlled test package using a public test identity, not a release.

To build a native desktop installer on Windows x64, Linux x64, or macOS ARM64,
install the UI dependencies with `npm ci` in `apps/desktop-ui`, then run:

```text
python tools/build-desktop-lab.py
python tools/build-desktop-lab.py --bundle
python tools/package-desktop-lab.py --output dist-artifacts
```

The first command compiles the UI, shell, and adjacent playback component. The
second packages those binaries using the pinned Tauri CLI. The last collects the
installer, portable archive, source metadata, and checksums into a new directory;
choose a new output path if it already exists. Local metadata records uncommitted
changes; only clean CI builds qualify for final Actions artifacts. Builds are
native to each host; Windows ARM64 and Intel macOS are not included.
Run the complete sequence again after changing the source or switching branches;
the collection command does not rebuild existing binaries or installers.

## Check a change

Run checks for the area changed. For example:

```powershell
cargo fmt --all -- --check
cargo test -p sonimesh-audio
python tools/check_doc_links.py
```

For the desktop UI, run `npm test` and `npm run build` in `apps/desktop-ui`.
The desktop shell and lab control library are standalone Cargo workspaces, so
the root workspace checks do not include their own tests. After building the UI,
also run:

```powershell
cargo +1.88.0 test --manifest-path apps/desktop-ui/src-tauri/Cargo.toml --locked --all-targets
cargo +1.88.0 test --manifest-path tools/paired-lab-control/Cargo.toml --locked --all-targets --all-features
```

CI additionally formats and lints both workspaces and builds native desktop
components. `./tools/build-windows-lab.ps1` remains the Windows wrapper for the
shared build command. Hardware-dependent ignored tests remain opt-in.

For Android, run `./gradlew lintDebug testDebugUnitTest assembleDebug` in
`apps/android` (use `.\gradlew.bat` on Windows).

For localization changes, also run `python tools/check_localization.py`.
Desktop catalogs live in `apps/desktop-ui/src/locales/`: English messages are
keys, and complete messages use named placeholders such as `{device}`. Android
uses `res/values*/strings.xml` in each app, with positional placeholders such as
`%1$s`. Edit these committed catalogs directly and keep placeholders consistent.
The checks validate all six translations; desktop tests also check literal
translation calls. Translate at the display boundary, preserving protocol states,
device names, and exported evidence. Android's `LocalizedText.kt` maps existing
canonical status messages to resources; extend it when adding a new status.

The [CI workflow](../.github/workflows/validate.yml) defines the complete automated
checks, including protocol vectors, Rust lint/tests, Android checks, UI checks,
and finite fuzz runs. [Fuzz instructions](../fuzz/README.md) cover targeted local
runs. Hardware-dependent tests require explicit device access; a software check
does not establish audible playback or physical latency.

Before running `python tools/check_ci_wiring.py` locally, install its YAML parser
with `python -m pip install -r tools/requirements-ci.txt`. The checker inspects
commands in required workflow steps and verifies that manual packaging reuses
those gates; comments, step names, and explicitly disabled or non-blocking steps
do not satisfy a build gate.

Pull requests and pushes to `main` run `Validation CI` for validation only. Feature
branches are validated through pull requests, avoiding a second workflow run for
the same pushed commit. Superseded runs on the same branch or pull request are
cancelled, and every job has a timeout. Workflow syntax is checked with
actionlint 1.7.12. Desktop JUnit reports and Android test and lint reports are
retained as Actions artifacts for 14 days, including when tests fail; fuzz crash
inputs are uploaded on failure.

## Tagged releases

Pushing a tag runs `Release CI` through the same complete validation and
packaging chain as a manual build. After every required job succeeds, CI creates
a GitHub Release containing the platform files as independent assets plus one
global `SHA256SUMS`. There is no outer wrapper archive; the Windows portable ZIP
and Linux/macOS portable tar.gz files remain because they are product formats.
Tags that contain a hyphen, such as `0.1.0-alpha.2`, are marked as prereleases.
Installers, portable archives, and the standalone Android APK include the full
tag version in their filenames, for example
`SoniMesh-0.1.0-alpha.2-windows-x64-setup.exe` and
`SoniMesh-0.1.0-alpha.2-android-debug.apk`.

Release assets remain available after the shorter-lived Actions artifacts
expire. Files from each matching `sonimesh-<platform>-<full commit>` artifact
are uploaded directly, except for the per-artifact `README.txt`,
`BUILD-INFO.json`, and `SHA256SUMS` metadata. Release filenames omit the short
commit and `-lab-` marker because the tag version and Release notes identify the
source and test status. Raw helper binaries from the combined lab keep their
runtime filenames. Re-running CI for an existing tag replaces that tag's
previous Release. Verify the downloaded files against the global `SHA256SUMS`.

## Manual CI test packages

Manual test packages are built by an **Actions → Build CI → Run workflow** run.
The build first calls `Validation CI` with artifact publishing enabled, then
calls the [packaging workflow](../.github/workflows/package.yml) only after all
applicable repository checks, Rust and UI platforms, native desktop targets, and
fuzz pass. Components come from that same run; it does not retrieve artifacts
from another run.

The `include_macos` manual input defaults to `true`. Keep it enabled for a
complete package. Disable it only when hosted macOS runners are unavailable;
that run omits both macOS validation and the macOS package while retaining every
gate for the other published platforms.

The completed build provides separate desktop and Android downloads plus the
original `sonimesh-controlled-lab-<full commit>` artifact. Pull requests and
ordinary `main` pushes run the same validation and installer smoke tests without
publishing final packages.

Download and extract the final artifact within 14 days. Each desktop artifact is
named `sonimesh-<platform>-<full commit>` and contains an installer, portable
archive, `README.txt`, `BUILD-INFO.json`, and `SHA256SUMS`. Filenames include the
version, short commit, and platform. Verify all four hashes before installing.

| Platform | Installation and runtime requirements |
| --- | --- |
| `windows-x64` | Run `*-setup.exe` on Windows 11. Installs for the current user; downloads WebView2 if absent. The portable ZIP requires WebView2 already installed. Keep both EXEs together. |
| `linux-x64` | On Ubuntu 24.04, run `sudo apt install ./SoniMesh-*.deb`. The tar.gz uses the same system libraries and is not a self-contained AppImage. |
| `macos-arm64` | Open the DMG and copy SoniMesh to Applications, or extract the portable tar.gz. Requires Apple Silicon and macOS 12+. The app is ad-hoc signed, without Apple notarization; macOS may block opening it. |
| Android | Install the APK from `sonimesh-android-<full commit>` on Android 12+. Download a desktop package from the same run. |

Desktop validation can also be run from this checkout:

```text
python tools/verify-desktop-distribution.py --path path/to/package --commit FULL_COMMIT --platform windows-x64
```

This checks the platform, source commit, clean checkout metadata, exact filenames,
and hashes. CI additionally installs, reinstalls the same version, and uninstalls
the Windows installer; installs the Linux deb and checks GUI startup under Xvfb;
and verifies the macOS app signature. Each native job executes the bundled
listener. These are software smoke tests, not cross-version upgrade or physical
audio tests. Bluetooth reception remains Windows-only.

The combined `sonimesh-controlled-lab-<full commit>` artifact retains these files:

- `sonimesh-desktop-shell.exe` and `paired-audio-lab.exe`: Windows x64 release builds.
- `opus-spike-debug.apk`: the Android experimental sender.
- `README.txt`: setup and usage instructions.
- `BUILD-INFO.json`: source commit, working tree state, and packaging time.
- `SHA256SUMS`: SHA-256 digests of the other five files.

Verify an extracted package from the repository with:

```powershell
./tools/test-controlled-lab.ps1 -Path C:/path/to/extracted-package
```

Both local builds and CI use the same packaging and verification scripts. They
check the complete file set, hashes, Windows x64 executable headers, the desktop
shell's GUI subsystem, and APK contents without opening apps or accessing audio
devices. The listener is a command-line executable that the shell starts without
a console window. The packaging scripts' regressions run with
`./tools/test-controlled-lab.ps1 -SelfTest` in CI.

The Windows executables and installer are unsigned and Android uses a debug signing key. A key
may differ between CI runs; if Android rejects an update, uninstall the previous
test APK first (which removes its saved settings). These are controlled lab
packages using the public test identity, not signed releases or proof of audible
playback. Intermediate `windows-lab-*`, `android-lab-*`, and `candidate-*` artifacts
are build components retained for seven days; choose final `sonimesh-*` artifacts.
