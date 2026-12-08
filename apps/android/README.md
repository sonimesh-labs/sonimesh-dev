# Android

Kotlin/Compose apps and reusable sender components.

- `app`: capture-only utility; it does not transmit audio.
- `opus-spike`: experimental audio sender used by the controlled lab.
- `audio-encoder`, `pairing-protocol`, `pairing-client`: shared components.
- `discovery-spike`, `tls-provider-spike`: separate platform experiments.

Use Java 21 and the checked-in Gradle wrapper. From this directory:

```powershell
.\gradlew.bat :opus-spike:assembleDebug --no-daemon
.\gradlew.bat lintDebug testDebugUnitTest --no-daemon
```

See [Build](../../docs/build.md) and [Usage](../../docs/usage.md). Capture and
sending belong to the foreground service; UI code handles consent and controls.
