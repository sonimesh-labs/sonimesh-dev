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
For Android, run `./gradlew lintDebug testDebugUnitTest assembleDebug` in
`apps/android` (use `.\gradlew.bat` on Windows).

The [CI workflow](../.github/workflows/ci.yml) defines the complete automated
checks, including protocol vectors, Rust lint/tests, Android checks, UI checks,
and finite fuzz runs. [Fuzz instructions](../fuzz/README.md) cover targeted local
runs. Hardware-dependent tests require explicit device access; a software check
does not establish audible playback or physical latency.
