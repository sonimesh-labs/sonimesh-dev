# Discovery experiment

Isolated Android local-network discovery and permission tests. This module is
not required for the first-version invitation-based connection workflow.

From `apps/android`, build with:

```powershell
.\gradlew.bat :discovery-spike:assembleDebug :discovery-spike:assembleDebugAndroidTest --no-daemon
```

Requires Android SDK platform 37.0. Device tests need an explicitly selected
test device. A successful discovery result does not authenticate a peer.
