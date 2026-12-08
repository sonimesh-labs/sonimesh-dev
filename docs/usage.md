# Usage

SoniMesh currently provides an experimental Android-to-Windows audio lab.
Use a controlled network: the lab's fixed public test identity does not provide
production peer authentication. See [Security](security-model.md).

## Start an experimental session

1. Build the local package using the [build guide](build.md).
2. Install `opus-spike-debug.apk` on the Android test device. The separate
   capture-only app does not send audio to the PC.
3. Run `sonimesh-desktop-shell.exe` with `paired-audio-lab.exe` beside it.
4. Select the intended Windows output and use its test tone to check the device.
5. In the lab panel, choose the PC's address reachable from the phone and start
   the listener. Both devices must be on a network that permits direct traffic.
6. Transfer the displayed invitation to the Android lab using its QR or paste
   controls, then start capture and grant the requested system permission.
7. Play audio in an application that permits playback capture. Adjust the
   received volume or mute on Windows. Stop sharing from Android or its
   foreground notification when finished.

The current interface includes experimental controls. Browser preview mode uses
synthetic state and does not receive audio. A connected session or increasing
packet count alone does not establish audible playback.

## If there is no sound

| Observation | Check |
| --- | --- |
| The phone cannot connect | PC address, listener state, ports, firewall, and network client isolation |
| No capturable audio is detected | Whether audio is playing, capture permission, selected usage, and source-app capture policy |
| The PC receives audio but you hear nothing | Selected output, receiver mute/volume, and Windows output volume |
| Audio stops after an interruption | Stop and start the session again; grant fresh capture permission if requested |

Use firewall rules limited to the required application and network profile;
do not disable the firewall to troubleshoot.

## Limitations

- Android and individual applications decide which playback can be captured.
  Silence does not identify the cause or prove that an app blocks capture.
- The first-version target is one Android phone and one Windows 11 PC. Broader
  device compatibility and physical latency are not guaranteed.
- Bluetooth tools in the repository are separate experiments.
- The current lab is not a signed release or the final connection workflow.
