# Usage

SoniMesh shares audio from one Android phone to a Windows 11 computer.
The current build is experimental and uses the existing audio lab underneath.
Use a controlled network: the lab's fixed public test identity does not provide
production peer authentication. See [Security](security-model.md).

## Start an experimental session

1. Build the local package using the [build guide](build.md).
2. Install `opus-spike-debug.apk` on the Android test device. The separate
   capture-only app does not send audio to the PC.
3. Run `sonimesh-desktop-shell.exe` with `paired-audio-lab.exe` beside it.
4. Keep both devices on the same local network. Windows prepares a connection
   code automatically when there is one available address. If several addresses
   are available, choose the PC's address on the phone's network and select
   **Create connection code**.
5. Open **SoniMesh** on Android, choose **Connect computer**, and scan the code.
   Alternatively, copy the invitation on Windows and paste it on Android.
   Selecting the displayed computer address on either screen copies it.
6. Check the target address, tap **Start sharing**, and grant the system
   permissions. Importing an invitation does not start audio capture. The
   Android ready screen can forget the saved computer when you want to switch.
7. Play audio in an application that permits playback capture. Windows provides
   one **Audio output** selector and **Phone audio** volume and mute controls.
   The default output follows Windows; selecting a device uses that device.
   The Android sharing screen and notification can also mute or unmute sending.
8. Stop sharing from Android or its notification, or choose **Disconnect phone**
   on Windows. Closing the desktop window hides it to the system tray; the
   receiver keeps running until you disconnect or explicitly exit SoniMesh.

Changing the Windows output while waiting creates a new connection code; import
the new invitation before starting. During sharing, the output selection updates
after the receiver acknowledges the change.

Changing the network takes effect when you create a new connection code.
Dismissing the address form keeps the current invitation.

Connection help is available on both screens. Windows help also offers an output
test tone after disconnecting. Experimental settings and counters are accessible
through **Developer tools** in help. The separate **SoniMesh Capture** APK is a
capture-only developer tool and does not send audio.

In the Windows app, **Ctrl+,** opens settings, **Ctrl+Shift+M** mutes or unmutes
phone audio during a local-network session, and **F5** refreshes the connection.
These shortcuts are listed in connection help.

## Tray and Windows startup

The desktop app keeps its current receiver state when its window is minimized or
closed. Use the SoniMesh tray icon to restore the window, mute or unmute an
active local-network session, stop receiving, open settings, or exit completely.
Exiting from the tray releases the current receiver and audio resources.

SoniMesh remembers the main window's position and size between launches, and
reopens on the last used **Local network** or **Bluetooth** page. If the saved
position is not visible on any connected display, the window opens centered at
the saved size. The last computer address used for a local-network connection
is reused when it is still available on this computer; otherwise the address
selection form is shown.

Open **Settings** from the main toolbar to manage startup behavior. **Launch
SoniMesh when you sign in to Windows** is optional and off by default. **Hide to
tray after startup** is on by default and applies only when login startup is
enabled. A login launch prepares the receiver to wait for a new connection; it
does not restore the previous phone, Bluetooth device, or playback session.

Windows can disable startup apps outside SoniMesh. Use **Check Windows startup
apps** in Settings if the app does not start after signing in.

Browser preview mode uses synthetic state and does not receive audio. Sending
and receiving indicators describe activity at that end of the connection;
they do not establish that sound is audible from the selected output.

## Receive media over Bluetooth

1. In the Windows desktop app, choose **Bluetooth**, then **Open Bluetooth settings**.
   Finish any active local-network session before switching.
2. Pair the phone in Windows **Bluetooth & devices**. The phone uses its built-in
   Bluetooth media playback and does not need the Android APK or a connection code.
3. Return to SoniMesh and choose **Refresh Bluetooth sources**. Select the phone
   and choose **Connect phone**.
4. If the app is waiting, connect to the PC from the phone's Bluetooth settings.
   Choose **Retry Bluetooth connection** if it stays in the waiting state.
   Play media on the phone and use Windows to select the playback device and adjust the volume.
5. Choose **Disconnect Bluetooth** to stop. **Local network** closes the
   Bluetooth connection and returns to the QR-based workflow.

Windows must report the paired phone as a compatible Bluetooth media source.
Bluetooth uses Windows system playback, so the app's local-network output and
phone volume controls apply only to local-network sessions. An open Bluetooth
connection does not establish audible playback.

## Language

Both apps follow the system language by default and support English, Simplified
Chinese, Traditional Chinese, Japanese, Korean, Spanish, and Brazilian Portuguese.
Open **Settings** on Windows to select a language explicitly or return to the
system setting. Android exposes the language choice on its main screen. Each
device remembers its own choice. Android 13 and later also expose the app
language in system settings.

Finish the Android permission request or stop sharing before changing language
inside the app. Device names, addresses, and copied diagnostic evidence keep
their original form. The steps above use the English button names.

## If there is no sound

| Observation | Check |
| --- | --- |
| The phone cannot connect | Same network, current connection code, PC address, firewall, and network client isolation |
| No capturable audio is detected | Whether audio is playing, capture permission, and source-app capture policy |
| The PC receives audio but you hear nothing | Selected output, receiver mute/volume, and Windows output volume |
| Audio stops after an interruption | Stop and start the session again; grant fresh capture permission if requested |

If a required permission was denied, **Open app settings** takes you to SoniMesh
in Android settings. After granting it, return to the app to continue connecting
or choose **Start sharing**. Returning from settings does not start capture
automatically.

Use firewall rules limited to the required application and network profile;
do not disable the firewall to troubleshoot.

## Limitations

- Android and individual applications decide which playback can be captured.
  Silence does not identify the cause or prove that an app blocks capture.
- The first-version target is one Android phone and one Windows 11 PC. Broader
  device compatibility and physical latency are not guaranteed.
- The current lab is not a signed release or the final connection workflow.
