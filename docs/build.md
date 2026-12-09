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

## Check a change

Run checks for the area changed. For example:

```powershell
cargo fmt --all -- --check
cargo test -p sonimesh-audio
python tools/check_doc_links.py
```

For the desktop UI, run `npm test` and `npm run build` in `apps/desktop-ui`.
The Windows shell and lab control library are standalone Cargo workspaces, so
the root workspace checks do not include their own tests. After building the UI,
also run:

```powershell
cargo +1.88.0 test --manifest-path apps/desktop-ui/src-tauri/Cargo.toml --locked --all-targets
cargo +1.88.0 test --manifest-path tools/paired-lab-control/Cargo.toml --locked --all-targets --all-features
```

CI additionally formats and lints both workspaces and builds the Windows release
components with `./tools/build-windows-lab.ps1`. Hardware-dependent ignored tests
remain opt-in.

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

The [CI workflow](../.github/workflows/ci.yml) defines the complete automated
checks, including protocol vectors, Rust lint/tests, Android checks, UI checks,
and finite fuzz runs. [Fuzz instructions](../fuzz/README.md) cover targeted local
runs. Hardware-dependent tests require explicit device access; a software check
does not establish audible playback or physical latency.

Before running `python tools/check_ci_wiring.py` locally, install its YAML parser
with `python -m pip install -r tools/requirements-ci.txt`. The checker inspects
commands in required workflow steps; comments, step names, and explicitly
disabled or non-blocking steps do not satisfy a build gate.

CI runs on pushes, pull requests, and manual dispatch. It cancels superseded runs
on the same branch or pull request and bounds each job with a timeout. Workflow
syntax is checked with actionlint 1.7.12. Desktop JUnit reports and Android test
and lint reports are retained as Actions artifacts for 14 days, including when
tests fail; fuzz crash inputs are uploaded on failure.
