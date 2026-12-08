# TLS provider experiment

Android tests for the pinned TLS and exporter behavior used by the pairing
protocol. This is a test module, not the audio sender.

From `apps/android`, build with:

```powershell
.\gradlew.bat :tls-provider-spike:assembleDebug :tls-provider-spike:assembleDebugAndroidTest --no-daemon
```

See the [security model](../../../docs/security-model.md) and
[pairing vectors](../../../docs/protocol/pairing-tls-binding-vectors.md).
