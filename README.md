# SoniMesh

SoniMesh is a small local audio bridge for listening to phone media through
the headphones or speakers connected to a desktop computer.

The project is experimental. The current build provides a controlled audio lab;
it is not ready for everyday use. CI provides experimental installation packages.

## Scope

- One Android phone and one Windows 11 PC on the same local network.
- Experimental Linux x64 and Apple Silicon macOS receivers for the same network workflow.
- Playback audio that Android and the source application allow to be captured.
- One computer output, with volume and mute controls for the received audio.
- An explicit connection and start/stop workflow.
- A system tray with optional Windows sign-in startup and hide-on-start behavior.
- Experimental Bluetooth media reception through Windows for a paired phone.
  This mode uses the phone's system Bluetooth settings and requires no phone app.

The first version focuses on this single-device workflow. Some apps, protected
media, and calls cannot be captured over the local network.

## Try the experimental build

For a prebuilt test package, open the latest [GitHub Release][releases] and
download the archive for your platform:

| Release platform | Downloads |
| --- | --- |
| `windows-x64` | Windows installer and portable ZIP |
| `linux-x64` | Ubuntu 24.04 `.deb` and portable tar.gz |
| `macos-arm64` | Apple Silicon `.dmg` and `.app` in tar.gz |
| `android` | Android debug APK |
| `controlled-lab` | Original Windows portable files plus Android APK |

Pushing a tag such as `0.1.0-alpha.1` runs the complete validation and packaging
chain, then creates a GitHub Release after every required job succeeds. Release
assets are uploaded as independent files without an outer wrapper archive.
Existing portable package formats remain unchanged. Releases whose tag contains
a hyphen are marked as prereleases.

See the [build guide](docs/build.md#tagged-releases) for installation,
requirements, and checksum verification. Linux and macOS are experimental
targets; CI does not validate physical audio playback.

To build the complete Windows/Android lab locally, install the prerequisites
in the [build guide](docs/build.md), then run from the repository root:

```powershell
Push-Location apps/desktop-ui
npm ci
Pop-Location
.\tools\build-controlled-lab.ps1
```

The script creates a directory under `target/controlled-lab/` containing the
desktop shell, listener, and Android debug APK. Follow the included instructions
and the [usage guide](docs/usage.md).

The lab uses a public test identity. Use it only on a controlled test network;
its invitation is not production authentication.

## Documentation

- [Usage and limitations](docs/usage.md)
- [Build and checks](docs/build.md)
- [Design overview](docs/architecture.md)
- [Security](docs/security-model.md)
- [Protocol reference](docs/protocol/README.md)

[releases]: https://github.com/sonimesh-labs/sonimesh-dev/releases
