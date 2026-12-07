# Development

## Prerequisites

- Rust 1.85.0 with `rustfmt` and Clippy;
- on Linux or WSL, nightly 2026-07-18 with `rust-src` plus `cargo-fuzz`
  0.13.2 for the optional local LibFuzzer targets;
- Java 21 and an Android SDK when phase 0A starts;
- Node.js 22.22.2 when the desktop control UI starts;
- Windows 11 and documented audio hardware for output validation.
- Rust 1.88 for the standalone Tauri desktop shell under
  `apps/desktop-ui/src-tauri`; the main Rust workspace remains compatible with
  Rust 1.85.
- CMake and a C toolchain for the native libopus build compiled by the
  `opus-codec-prototype` workspace member; a Visual Studio install works, and
  newer CMake releases need `CMAKE_POLICY_VERSION_MINIMUM=3.5` because the
  bundled libopus uses a pre-3.5 policy floor.

The portable Rust workspace builds without an Android SDK, audio device, or
network service; the native libopus member also needs CMake and a C toolchain
(see the Opus codec prototype section below). The capture-only Android
prototype requires the checked-in Gradle wrapper, Java 21, Android API 36, and
Android Build Tools 35.0.0. The isolated Android 17 discovery spike additionally
requires the Android API 37.0 platform.

The capture-only app keeps a bounded, in-memory summary of the latest capture
run. Once observations exist, **Copy capture evidence** places the current
status, selected usage group, observed format, duration, frame counters, and read errors on the
device clipboard for attaching to a local test report. The text is an operator
summary, not a raw-audio export or a production diagnostic bundle; it is cleared
when a new capture request begins. **Share evidence** sends the same bounded text
summary through the platform share sheet; it does not share PCM or an audio file.
On 2026-11-23, an API 37 x86_64 emulator capture was stopped after 27.7 seconds;
the screen retained the observed 48 kHz stereo format, buffer sizes, and final
frame counters. This silent emulator run checks the display and lifecycle path,
not physical-device capture or audio playback.
While a capture is active, the foreground notification also shows elapsed
capture duration in its subtext and updates from the same bounded evidence
clock. This keeps the run's liveness visible when the activity is off-screen;
the notification still exposes only control text and no audio data. Tapping its
content action returns to the capture activity without changing the running
service.

The capture-only screen places its controls immediately after the status card;
session metrics and evidence follow below them. During capture, the stop and
test-tone controls appear before the disabled source selector.
Before starting, the capture-only screen lets the operator choose **Media**,
**Game**, **Other**, or **All supported** (the three groups together).
Media remains the default. The choice is passed to the
foreground service for that capture session only; it does not identify the
source application, override Android capture policy, or change the observed
format reported by the service.
While capture is active, **Start test tone** plays a low-amplitude local tone using the
current session's selected usage; **All supported** uses Media. Stop it with the
same control. The tone also stops when capture ends or the activity leaves the
foreground. Use the signal and evidence counters to check this app's own audio;
success does not mean another application permits playback capture. Device and
system audio policy still apply.
**Check supported usages** waits for a measured quiet interval before playing
one short local tone for Media, Game, and Other in the same capture session. If
capture stays non-silent, the check stops and asks the operator to pause other
audio. A signal observed while a tone plays may still come from another source
that starts during the test; the check does not identify the source. Leaving the
activity or stopping capture cancels the sequence. A
dedicated **Cancel usage check** button is available while it runs; using the
test tone control also cancels the sequence and starts or stops the manual tone.
On 2026-11-25, API 37 x86_64 instrumentation completed the quiet check, observed
an inconclusive result with a continuous background tone, and retried successfully
after stopping it without restarting capture. Physical-device behavior remains open.
This checks only SoniMesh's own playback under those usage tags; it does not
predict another app's capture behavior. Copying or sharing capture evidence
includes the completed usage check result from that capture session. The result
is retained through activity recreation, and is cleared when another check starts.
An in-progress sequence is canceled when the activity leaves the foreground;
a canceled or inconclusive attempt does not retain the earlier result in evidence.
The local observations also show the highest PCM sample magnitude seen during
the current run as a percentage of full scale. It helps distinguish a very weak
signal from silence, but is not an audible loudness or quality measurement. The
status card displays a normalized recent peak since the previous state update;
it can fall after the source goes silent. This is not an instantaneous level
meter or loudness measurement. The run peak remains in local observations.
On 2026-11-25, API 37 x86_64 emulator instrumentation observed a nonzero
recent peak during the built-in tone and zero after the tone stopped, while the
run peak remained nonzero. This is capture-state evidence, not audible playback.
On 2026-11-25, API 37 x86_64 emulator instrumentation passed the built-in tone
capture/stop/restart/activity-recreation flow, the active-session activity-
reopen/source-retention flow, and capture of each supported usage in one
session. The scroll helper searches upward first for stop controls after
locating lower source controls, and includes the visible text snapshot when it
cannot find a control. Earlier attempts hit an Android System UI
not-responding dialog; dismissing it and allowing the emulator to settle cleared
that transient failure. These results do not establish audible output or
physical-device behavior. An earlier instrumentation run verified the run-peak
display while the tone was captured.
On 2026-11-23, an API 37 x86_64 emulator accepted **All supported** and began
capturing after fresh consent; the screen showed the selected usage, increasing
silent-frame counts, and zero read errors. No playback source was exercised in
that run, so it does not verify signal capture for each usage or on a physical
device.

For the device-side all-usage check, use an isolated English-language API 37
emulator with no other audio playing. From `apps/android`, build and install
`:app:assembleDebug` and `:app:assembleDebugAndroidTest`, grant `RECORD_AUDIO`
and `POST_NOTIFICATIONS` to `com.sonimesh.sender`, then run:

~~~powershell
adb shell am instrument -r -w -e class com.sonimesh.sender.AllUsagesCaptureTest com.sonimesh.sender.test/androidx.test.runner.AndroidJUnitRunner
~~~

The test grants fresh projection consent through the system UI and plays a
generated tone for each usage in one capture session. It waits for silence
between tones and checks for new non-silent captured frames. It also starts
immediately after selecting the usage to check that the selection reaches the
service without waiting for a redraw. On 2026-11-23 it
passed twice on an API 37 x86_64 emulator; this is not a physical-device or
source-app compatibility claim. CI builds the test APK but does not run it.
On 2026-11-24, the same emulator test also checked that the capture notification
changes between no capturable audio and observed signal for each usage. The
notification reports a signal observation, not the cause of silence.
On 2026-11-25, the API 37 x86_64 emulator also passed
`notification_stop_action_ends_capture_from_background`: after moving the
activity to the Home screen, the foreground notification's Stop action ended the
capture and removed the notification. This verifies the emulator service and
notification lifecycle only; it is not evidence for physical-device background
execution or vendor power-management behavior.
The same API 37 AVD passed `capture_remains_active_while_screen_is_off` with a
swipe keyguard enabled: `KeyguardManager.isKeyguardLocked` and
`PowerManager.isInteractive == false` were both observed while capture and its
foreground notification remained active; after wake and keyguard dismissal, the
activity still stopped capture normally. The stock AVD had its lock screen
disabled, so the test setup used `adb shell locksettings set-disabled false`.
Record the original value from `adb shell locksettings get-disabled` and restore
it after the run; the default AVD value was restored with
`adb shell locksettings set-disabled true`. This emulator run does not establish
physical-device lock-screen behavior or battery impact.
To repeat the lock-screen row, select the API 37 AVD and record its current
lock-screen setting. If `adb shell locksettings get-disabled` prints `true`,
enable the swipe keyguard for the test:

~~~powershell
adb shell locksettings set-disabled false
adb shell am instrument -r -w -e class com.sonimesh.sender.AllUsagesCaptureTest#capture_remains_active_while_screen_is_off com.sonimesh.sender.test/androidx.test.runner.AndroidJUnitRunner
adb shell locksettings set-disabled true
~~~

Restore the recorded setting rather than blindly applying the last command when
the AVD was already configured with a keyguard.

### Android Opus interoperability lab

The paired-audio interoperability lab exercises the real pairing, Hello and
start/stop control messages together with protected UDP and software decoding.
During an active capture, **Play latency probe** plays the single 48 kHz MLS
sequence described in [testing and measurement](./testing-and-measurement.md).
It uses the active capture usage, stops when the activity leaves the foreground
or capture ends, and does not record or calculate latency.
On 2026-11-25, API 37 x86_64 emulator instrumentation observed the probe in
local capture during a paired loopback session and the desktop software listener
finished successfully. This does not establish a physical latency measurement.
It uses a public fixed invitation and is intended only for a controlled lab
network. Its default is emulator and desktop loopback. From `apps/android`, build
`:opus-spike:assembleDebug` and `:opus-spike:assembleDebugAndroidTest`, then
install both APKs. Set up
`adb reverse tcp:47610 tcp:47610` and run from the repository root:

~~~powershell
cargo run -p opus-codec-prototype --bin paired-audio-lab -- --require-tone
~~~

The listener prints `SPKI_HEX` and a complete lab-only `INVITATION_HEX`. Its
TLS identity is fixed: the secp256r1 test key pair published in RFC 6979
Appendix A.2.5, wrapped as PKCS#8. The same host and control port therefore
always print the same `SPKI_HEX` and `INVITATION_HEX`, and an invitation applied
once on Android keeps working after the desktop listener restarts. The key is
public test data, not product identity storage; a lab setup saved by an older
listener build must apply the invitation once. A unit test pins the SPKI and a
process test compares two listener launches. On 2026-12-05, an API 37 x86_64
emulator paired with this identity and decoded 155 tone packets with no late
packets or resynchronization drops. The same emulator reported `Desktop
connection failed` and ended the session during pairing when the listener
presented an Ed25519 certificate instead, so the lab stays on P-256; this
observes only the bundled Conscrypt client and is not a general Ed25519
compatibility claim. In the
listener's `--media-port 0` mode, `MEDIA-PORT` reports the selected UDP port;
the desktop probe can request this mode and includes the port in its direct
invitation. Manual clients must use that reported port.
The listener also accepts `--control-port 0` to choose a TCP port; it reports
`CONTROL-PORT` and includes that port in the invitation. An emulator using ADB
reverse still needs a matching mapping for the selected port.

In the Android lab activity, paste `INVITATION_HEX` into **Lab invitation payload** and
tap **Apply invitation payload** to fill the SPKI and paired control address.
The desktop output probe provides **Copy invitation** and **Share invitation**
beside the displayed payload. Sharing uses the system share API when available
and falls back to copying when the API is missing or rejects the payload, including
when unsupported by the WebView. A user-cancelled share leaves the existing notice
unchanged; if copying is also unavailable, the read-only payload can still be
selected manually.
The Android lab's **Paste lab invitation** button reads the current clipboard,
rejects empty or oversized text, and fills the invitation field for review before
the operator applies it.
For a direct flow, **Paste invitation and start paired capture** validates the
clipboard payload, applies its control settings and optional UDP address, then
uses the same capture permission and start flow as the scan-and-start action.
Invalid clipboard contents leave capture stopped.
It also accepts a shared `text/plain` invitation from the Android share sheet and
fills the same field without starting capture automatically. An edited or cleared
invitation remains unchanged when the activity is recreated. Both paths reject
empty, oversized, or non-hexadecimal text before filling the field.
For a LAN where both routes use the same address, **Apply invitation and use
address for UDP** also fills the UDP destination. A loopback invitation leaves
the UDP destination unchanged for ADB reverse; enter the emulator host alias
separately. The payload contains the fixed public lab fixture secret and is not a production QR or a
persistent trust record. When control and UDP use the same LAN address, **Use
control address for UDP** copies it explicitly; loopback is rejected because
ADB reverse does not forward UDP. Reopening the activity keeps the active capture
or failure status instead of replacing it with the saved-setup reminder. If using
the same lab invitation for a retry, the activity retains its complete payload;
editing its SPKI or control host switches to manual setup and clears the saved
invitation. This reuse applies to the public lab fixture, not production pairing.
If using the older manual setup, copy the printed
`SPKI_HEX` into `$pin` and run:

~~~powershell
adb shell am instrument -w -e pairingSpkiHex $pin -e class 'com.sonimesh.opusspike.PairedAudioInteropTest#pairs_starts_sends_opus_and_stops' com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

For the complete invitation path, install both APKs and pass the captured
payload directly to the instrumentation. Keep the invitation in a shell
variable rather than recording it in logs:

~~~powershell
adb shell am instrument -w -e pairingInvitationHex $invitationHex -e mediaHost 10.0.2.2 -e class 'com.sonimesh.opusspike.PairedAudioInteropTest#pairs_starts_sends_opus_and_stops' com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

The same payload can drive the interactive capture service. Grant
`RECORD_AUDIO` on the test emulator first when the permission dialog is not part
of the run, then select the entire-screen capture option when prompted:

~~~powershell
adb shell pm grant com.sonimesh.opusspike android.permission.RECORD_AUDIO
adb shell am instrument -w -e pairingInvitationHex $invitationHex -e mediaHost 10.0.2.2 -e class 'com.sonimesh.opusspike.PairedCaptureTest#captures_tone_after_pairing_and_stops' com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

To check another capture after stopping, start the listener with
`--keep-listening --require-tone` and run the same command with the test method
`captures_again_after_stopping`. It starts and stops two capture sessions in
separate activity launches, granting fresh screen-capture consent each time.
On 2026-11-23, an API 37 x86_64 emulator using the manual SPKI, ADB-reversed
control, and emulator UDP decoded 154 frames in each session with nonzero PCM
peaks; this is software evidence, not a physical WLAN, audible playback, or
latency measurement.
On 2026-12-07, `PairedCaptureTest#captures_again_after_stopping` passed on the
API 37 x86_64 `Medium_Phone_API_37.0` AVD against the playback-enabled software
listener. It completed two separate capture authorizations and paired sessions;
the listener decoded 154 frames in the first session and 152 in the second,
with one late packet in the second session and three PLC frames in each. This
confirms the repeated capture workflow while keeping its timing variation
visible; it is not physical WLAN, audible-playback, or latency evidence.

To run the whole `PairedCaptureTest` class, pass the class name with the
invitation and `mediaHost` arguments. Methods that need listener injections are
skipped when their arguments are absent. The soak method also requires
`-e soakSeconds N` (10 to 86400); it skips in the ordinary suite. `notificationDenialDoesNotStartCapture`
skips itself once notification permission is granted: on the Android 17 image,
revoking an already-granted permission kills the app process and ends the
instrumentation with `Process crashed`, so its denial path needs a permission
that has not been granted yet. To exercise it again, stop the app and run
`adb shell pm revoke com.sonimesh.opusspike android.permission.POST_NOTIFICATIONS`
first.
On 2026-12-05, the class passed 22 tests on an API 37 x86_64 emulator against a
software listener; the denial method also passed alone from the not-granted
state and skipped within 0.3 seconds from the granted state. The run
followed two repairs: since the test tone was changed to stop in the background
and at capture end, the mute test had expected capture to stay active after
returning from the notification, and the usage test's final check had expected
the tone to outlive capture. Both now restart the tone explicitly. Each capture
test also stops a capture left behind by an earlier failed test instead of
failing on the missing consent dialog. This is software loopback evidence, not
physical WLAN or audible-playback evidence.
On 2026-12-07, the full `opus-spike:connectedDebugAndroidTest` suite executed
98 tests on the same API 37 AVD with zero failures and 26 skipped cases;
listener-backed cases and the parameterized soak case were skipped because no
external arguments were provided. Gradle's terminal summary reports 124 total
cases because it includes those skipped cases. This is an emulator test result,
not physical-device evidence.
On 2026-12-07, the standalone `PairedAudioInteropTest#pairs_starts_sends_opus_and_stops`
case passed on the same API 37 x86_64 AVD after installing freshly built debug
and test APKs. The test paired through the ADB-reversed control port, sent the
synthetic Opus stream, and stopped cleanly against `paired-audio-lab`; this is a
software loopback check and does not establish MediaProjection capture, physical
WLAN, audible playback, or end-to-end latency.
The same day, `PairedCaptureTest#captures_tone_after_pairing_and_stops` also
passed against the keep-listening fixture. It exercised the interactive capture
consent path, MediaCodec encoding, ADB-reversed control, emulator UDP, and clean
stop; the listener reported an average encoded payload of 90 kbps. This remains
API 37 emulator loopback evidence, not physical-device capture, physical WLAN,
audible playback, or a latency measurement.
Also on 2026-12-07, `PairedCaptureTest#keeps_capturing_tone_after_activity_recreation`
passed on the same AVD. The listener observed 308 accepted packets, 307 decoded
frames, one late packet, and three PLC frames while the activity was recreated;
the instrumentation reported a 94 kbps average encoded payload. This confirms
service-owned capture survives the activity recreation path in the emulator;
it does not qualify background execution on physical devices or audible output.
Also on 2026-12-07, `PairedCaptureTest#captures_after_pasted_invitation` passed
on this AVD against the keep-listening software listener. It accepted the pasted
invitation, obtained screen-capture consent, encoded the built-in tone, and
stopped with a confirmed control response; the listener received 167 packets and
decoded 164 frames with zero rejects and zero resynchronization drops. This is
emulator loopback evidence only, not physical WLAN, physical-device capture,
audible playback, or end-to-end latency.
The same day, the parameterized `keeps_paired_capture_for_requested_soak_duration`
case passed for 10 seconds after granting the emulator's notification and record
permissions. Android reported 506 packets during the active interval and a
94 kbps encoded-payload average; the listener accepted 512 packets and decoded
512 frames with no gaps, late packets, or resynchronization drops. This is a
short emulator loopback liveness check, not a long-run drift, power, or physical
device qualification.

To test the paired media path with controlled UDP impairments on the desktop,
start the listener and relay in separate terminals from the repository root:

~~~powershell
cargo run -p opus-codec-prototype --bin paired-audio-lab -- --media-port 39094 --status --require-tone
cargo run -p sonimesh-network-simulator --bin udp-impairment-relay -- --seconds 120 --seed 17 --loss 10 --delay-ms 20 --jitter-ms 5 --reorder 10 --reorder-delay-ms 30
~~~

Run the instrumentation command above while both are running. The sender defaults
to UDP port 39093; the relay forwards to the listener on 39094. Defaults bind
only to loopback. For a physical sender, use the listener's existing `--bind`
and `--host` options and bind the relay to the intended interface with
`--listen IPv4:39093`. The relay accepts at most 1,200 bytes per datagram, queues
at most 256 copies by default, and reports its profile, drops, forwarded copies,
and copies still queued when its configured duration ends. Queued copies are discarded at
exit; choose a duration that covers setup, capture, and drain. Its seed fixes
model decisions for the received packet sequence, but actual arrival and delivery
timing depend on the host and OS. The control channel is not impaired.
Use `--seconds 28800` for an eight-hour run; the duration may be set from one
second to 24 hours. This option alone does not establish a completed soak.
Add `--report-seconds 5` to print cumulative relay counters every five seconds
while it runs. Periodic reports are disabled by default; output can affect live
scheduling, and counters do not establish desktop receipt or playback.
Reports also include cumulative in-limit UDP payload bytes (`received_bytes`,
including packets later dropped by the model),
payload bytes sent by the relay (`forwarded_bytes`, including duplicates), and
the highest number of copies queued at once (`peak_queued`). Oversized datagrams
are excluded from the byte counts. Compare byte-counter differences over the
reported elapsed time to estimate traffic rates; socket sends do not prove receipt.
For repeated short outages, add `--burst-interval 50 --burst-length 4` to
drop four consecutive submitted packets after the first 50 and again every 50
submissions thereafter. The interval counts packets received by the relay, not
time; the length must not exceed the interval. Both default to zero (no burst).
For a constrained-link experiment, add `--bandwidth-bytes-per-second 12000`
and `--queue-packets 32`. The bandwidth counts UDP payload bytes, including the
protected media header and authentication tag, but excludes UDP, IP, and link-layer
headers. Zero bandwidth (the default) disables shaping; the supported range is
0 to 1,000,000,000 bytes per second. The queue limit counts scheduled copies,
including duplicates, and ranges from 1 to 4096 (default 256). Once full, the
relay drops additional copies and reports them in `capacity_dropped_copies`.
The model rounds each serialized copy up to whole milliseconds; the live host's
scheduling and socket buffers also affect the observed result.

For a desktop-only software check without Android, run the relay with loopback
listen port 39093 and forward port 39094, then run
`cargo run -p opus-codec-prototype --bin local-audio -- --check-via-relay 39093 39094`.
This sends a generated Opus tone through the protected UDP path and checks the
decoded software render. It uses a fixed test key and binds both endpoints to
loopback; it does not test Android capture, authenticated pairing, or audible
output. Loss or excessive delay can make this strict check fail. It waits for
each frame before sending the next, so it does not reproduce a continuously
paced sender or by itself test congestion. On 2026-11-24 a Windows software
run with 12,000 bytes/second and a 32-copy queue decoded 100 frames and observed
a nonzero software-render peak; the relay reported 100 shaped copies, 30,159 payload bytes, and
no queue-capacity drops. This is not Android or physical WLAN evidence.

To exercise a paced software stream, start these commands in separate terminals
from the repository root. The relay runs long enough to cover the sender's
stream and its final playout ticks. The sender defaults to two seconds; pass
`--seconds N` to choose a run from one second to one hour. Set the relay duration
longer than the sender run so the final frames can drain:

~~~powershell
cargo run -p sonimesh-network-simulator --bin udp-impairment-relay -- --listen 127.0.0.1:39093 --forward 127.0.0.1:39094 --seconds 15 --loss 5 --delay-ms 20 --jitter-ms 5 --queue-packets 32
cargo run -p opus-codec-prototype --bin local-audio -- --stream-via-relay 39093 39094 --seconds 10
~~~

The paced sender emits one 20 ms frame at a time. Its receiver reports admitted,
decoded, concealed, and empty playout ticks, and the command fails if the software
render is silent. Relay and receiver summaries describe the software path only;
live host scheduling is not deterministic timing evidence.
On 2026-11-24, a Windows loopback run with 5% configured loss, 20 ms base delay,
and 5 ms jitter decoded 94 frames and concealed 6, matching the relay's 94
forwarded copies. With the same profile plus a 12,000-byte/second limit and a
32-copy queue, the relay forwarded 94 copies by shutdown while the two-second
playout had decoded 1 frame and concealed 99; its peak modeled queue was 18.
That run shows the configured rate cannot sustain this prototype's encoded
stream with a 60 ms startup buffer. Neither run measures physical network timing
or listening quality.

The desktop output probe can instead start the playback-enabled listener: set
its **Receiver UDP port** to 39094 and run the relay separately. Restore the
default port 39093 for a direct connection. Android's **Desktop UDP port** is
independent and defaults to 39093; set it to the relay's listen port or the
listener's media port for a direct connection. Changing either setting does not
configure the other endpoint.
The probe shows the running listener's configured UDP port separately from the
settings for its next start, including after the probe view is reopened. This
is the requested port, not a connectivity or successful-bind check.
For the paired capture instrumentation, pass `-e mediaPort 39094` when testing
a direct listener started with `--media-port 39094`; omit it for the default.
This argument applies to `PairedCaptureTest`, which drives the interactive lab
service, and to `PairedAudioInteropTest`, which sends synthetic Opus directly.
On 2026-11-24 an API 37 x86_64 emulator used port 39094 for a direct paired
capture; the listener authenticated and decoded 155 packets with a software PCM
peak of 0.094. This does not verify physical WLAN or audible playback.

On 2026-11-24, one API 37 x86_64 emulator run sent 100 encoded packets through
the example profile. The relay reported 14 random losses and 12 packets given
extra reorder delay; the listener authenticated 86 packets, decoded 75 frames,
and reported a 0.249 software PCM peak. This validates the software lab path,
not physical WLAN, playback quality, or acoustic latency.

Another API 37 x86_64 emulator run on 2026-11-24 used `--burst-interval 20
--burst-length 4 --delay-ms 0 --jitter-ms 0` with the same capture test. The
relay received 156 packets and dropped 28 in bursts; the listener authenticated
and decoded 128 packets, reported 31 PLC decisions and a 0.098 software PCM
peak. This exercises repeated interruption on the software lab path, not
physical WLAN, audible quality, or acoustic latency.

The test synthesizes and encodes a tone; the desktop acknowledges start only
after binding its UDP receiver with the pairing-derived root and acknowledges
stop after retiring it. Successful runs report the decoded frame count and
software PCM peak. During live playout, the paired lab uses Opus packet-loss
concealment for missing frames, including when the jitter buffer is empty. After
three consecutive concealed frames and an empty buffer it waits for fresh media
to re-establish playout. This is a fixed lab policy, not adaptive jitter control.
On stop, the paired lab briefly polls for trailing UDP and
plays out buffered frames before closing the receiver, with a fixed upper time
limit. UDP does not identify the final packet, so this is best effort and does
not guarantee that every frame or hardware output buffer has played. On
2026-11-22, two API 37 x86_64 emulator runs decoded 100
and 92 frames respectively, each with a peak of 0.250; the discrepancy has not
been characterized. This is not playback-capture, physical WLAN, listening,
latency, persistent trust, or production UI evidence. The interactive audio lab
also has a **Start paired UDP capture** mode: start `paired-audio-lab` without
`--require-tone`, paste its printed SPKI_HEX in the app, select that mode,
grant capture consent, and play a capturable source or use **Start test tone**.
The lab's capture usage selector applies to the next capture session: **All**
includes media, game and unknown usage, while the other choices select one
usage. The test tone is a looping 1 kHz signal at either 48 kHz or 44.1 kHz,
depending on the output formats accepted by the device. A new test tone uses
the current capture session's usage while the service is starting, running, or
stopping; otherwise it uses the selector.
**All** uses Media. Changing the selector does not change a tone already
playing: stop and restart the tone to apply the applicable usage. On
the interactive lab screen, **Copy lab evidence** copies a bounded text summary
of the current status, session request, sender queue drops, sent packet count,
encoded payload average, and the latest capture signal state. For UDP sessions,
the screen and evidence also show the requested destination port from the
current or most recent session, independently of the next-session field. This
does not confirm desktop receipt. On 2026-11-24 an API 37 x86_64 emulator
displayed port 39094 during paired capture; the listener authenticated and
decoded 174 packets with a software PCM peak of 0.093. This is software-lab
evidence, not physical WLAN or audible playback. The signal state
is **no capturable audio** after a bounded silent interval, **signal detected**
after non-zero PCM arrives, or unknown before the capture has produced enough
samples. The same evidence includes elapsed capture duration in seconds for the
current or most recent capture. It excludes the invitation, SPKI, and audio
data.
**Share lab evidence** sends that same text summary through the Android share
sheet; if no share target is installed, the activity reports that locally.
The displayed status message is bounded before it reaches the screen or the
evidence summary, so an unexpectedly long listener error cannot expand the
operator report without limit.
After a valid invitation is applied, the lab keeps the invitation, desktop SPKI,
control address, and last UDP address in the app's private preferences so the
next activity launch can resume the same controlled-lab setup. The screen shows
that the setup was restored and provides **Clear saved lab setup** to remove
those values and reset the address fields. This convenience is for the public
lab fixture; it is not a persistent product trust store.
On 2026-11-23, an API 37 x86_64 emulator test checked all four
choices and confirmed the playing tone retains its usage across activity
recreation; this checks audio attributes, not audible output. Android and the source application still
control whether playback can be captured; the selector does not select apps.
The paired-capture instrumentation method `tone_follows_active_capture_usage`
also exercises a Media capture while the next selection changes to Game. It
waits for silence, recreates the activity, restarts the tone, and checks that
the capture detects signal again before testing the selection after stop.
On 2026-11-23, this test passed on an API 37 x86_64 emulator using ADB-reversed
control and emulator UDP; the software listener decoded 276 frames with a
cumulative peak of 0.102. The signal transition is observed on Android; the
listener's cumulative peak does not isolate the restarted tone. This does not
establish physical WLAN, device playback, or audible output.
An invitation pasted into the lab but not yet applied remains in the field if
Android recreates the activity, so it can still be reviewed and applied.
The lab also lets the operator request 64, 96 (default), or 128 kbps Opus for
the next capture. This is a MediaCodec target, not a measured or guaranteed
bitrate; changing the selector does not reconfigure an active capture. The
usage and bitrate selectors are retained in the app's private preferences, so
the next lab launch keeps the operator's last choices; they still only apply
when a new capture starts.
When a paired TCP connection is refused during startup, the service retries up
to five times at one-second intervals while retaining the current projection.
The status reports the wait, and Stop cancels it. Other connection failures are
reported without this startup retry. After an established paired session drops,
the experimental sender keeps its current projection, AudioRecord, and encoder
running while it retries a new paired media session with a 500 ms to 4 s bounded
backoff. Encoded packets from the retired session are discarded before sending
under the new session. Twelve consecutive unsuccessful reconnect attempts end
capture with an actionable status; a media session must stay established for
at least ten seconds to reset that count. A shorter session counts as a failure.
Stop cancels an in-progress retry. Automatic recovery
requires the desktop lab to stay running with `--keep-listening`; otherwise the
retry eventually ends. This behavior uses the public fixed lab fixture and is
not the product pairing or reconnect policy.
The paired UDP sender waits for a minimum 10 ms gap between sends to limit bursts
from encoder output; the existing bounded queue may still discard older frames
if production outpaces sending. This can add queueing delay and is a lab policy,
not an audio-quality or latency guarantee. On 2026-11-26, an API 37 x86_64
paired-probe run with Windows playback passed and observed one interval under
10 ms among 420 sender-side observations. The listener decoded 421 frames,
reported three PLC decisions, no late packets or resynchronization drops, and
detected the probe. Observer timing and host scheduling vary; this single run
does not establish a quality improvement, audible output, or physical WLAN results.
After moving queue removal until after the send wait, a further API 37 run with
Windows playback also passed and detected the probe. The sender reported one
sub-10-ms interval out of 425; the receiver decoded 399 of 426 packets and
reported 24 PLC decisions, 19 late packets and eight resynchronization drops.
This uncontrolled run did not reproduce the previous run's clean late/drop
counters, and does not identify the cause or establish a quality comparison.
After increasing the paired listener's jitter storage to 16 frames, a 2026-11-26
API 37 emulator run initially caused a Windows main-thread stack overflow during
stream startup. With the listener loop moved to a 4 MiB stack, the same paired
capture test passed using 120 ms startup buffering, adaptive playout, and Windows
output. It reported 423 accepted and decoded frames, zero late packets, PLC or
resync drops, 977 output callbacks and no output errors. One of 422 sender
intervals was under 10 ms. The capture test observed its local probe; the
listener checked decoded signal, not probe correlation. This single emulator
run does not demonstrate audible playback, physical WLAN quality, or latency.
The `paired_lab_process` integration test launches the actual listener and uses
TLS pairing, negotiated 10/20 ms streams, and protected UDP with native Opus in
software. It checks process startup and clean completion without a sound device;
on Windows it failed when the listener was temporarily returned to the smaller
main-thread stack, reproducing the startup regression as a connection reset.
It also sends a paced 20 ms native-Opus probe through the real paired listener
with 120 ms startup buffering and adaptive playout, and requires correlation at
the decoded output. This host-generated signal does not test Android capture or
MediaCodec, a physical network, audible playback, or physical latency.
The listener's in-process loopback test
`receiver_runs_negotiated_ten_and_twenty_ms_opus_on_udp_loopback` failed
intermittently on one Windows host on 2026-12-05: the receiver thread ended
before replying to the stream start, which reached the test client as an
unexpected end of file. A test binary built before that day's lab changes
showed the same failure, and the test then passed 23 consecutive runs. The
cause was not captured; the test now reports the receiver's error if it recurs.
After the paired lab's empty-stream recovery was moved before packet polling,
an API 37 x86_64 emulator run of `plays_latency_probe_during_paired_capture`
used Windows playback and a loopback relay configured with
`--burst-interval 50 --burst-length 6 --delay-ms 0 --jitter-ms 0`. The Android
test passed, and the relay reported 415 submitted packets, 48 burst drops, and
367 forwarded packets. The receiver reported 367 decoded frames, 51 PLC
decisions, no late or resynchronization-dropped frames, 944 output callbacks,
and no output errors. This run did not instrument whether the new reset branch
executed; it does not establish audible continuity, physical WLAN behavior, or
a quality comparison. The test checked the probe in Android capture; the
receiver was not configured to detect it.
While reconnecting, the connection status remains visible even if the capture
signal changes; the separate capture-signal indicator continues to update.
The indicator reports signal on the first non-silent capture read, including
when a new capture starts with audio already playing.

To verify one established-session interruption on an API 37 emulator, start the
listener with a one-time control disconnect after five seconds:

~~~powershell
adb reverse tcp:47610 tcp:47610
cargo run -p opus-codec-prototype --bin paired-audio-lab -- --bind 0.0.0.0 --host 10.0.2.2 --keep-listening --disconnect-after-ms 5000 --require-tone --status
~~~

Use the printed `INVITATION_HEX` and run the instrumentation method below. The
listener closes only the first control session, then accepts the Android
reconnect using the same public lab invitation. The test checks that capture
duration continues and the service remains active without a second projection
consent. This is emulator loopback evidence, not physical WLAN or audible
continuity evidence.

On 2026-11-25, two subsequent runs on the API 37 x86_64 emulator failed at the
initial visible `Capturing audio` assertion, before the test reached its
reconnect assertions. Android logs recorded an initial media session and a
second session after the injected disconnect in both runs, but these logs do
not establish that capture or audio delivery continued. The cause of the missing
visible status remains unverified; the instrumentation must be rerun and
investigated rather than counted as a pass. A further diagnostic run observed
`Connecting` with no capture duration or sent count at the startup assertion;
its log showed slow codec initialization and an `AudioRecord.start` binder call.
One earlier retry logged a MediaCodec configuration failure. A longer run timed
out at 240 seconds, although the second listener session reported 167 decoded
frames with nonzero peak. This is partial loopback evidence, not a passing
instrumentation result or audible-playback evidence.
After restarting the API 37 emulator on 2026-11-25, the original five-second
disconnect instrumentation passed with capture continuing through reconnection.
A separate paired-session instrumentation observed the preparation status
before the capturing status and completed normally. These runs do not establish
physical WLAN reliability or audible playback.
On 2026-12-07, the test passed on `Medium_Phone_API_37.0` with the playback-enabled
listener starting at receiver volume zero. The test now restarts its local tone
after returning from the reconnecting notification and waits for capture signal
to resume. Android restored the desktop session without a second projection
consent, advanced capture duration, and continued increasing its media-send
count. The listener accepted and decoded 162 frames in the reconnected session
with three PLC frames, one rejected packet, no late packets, and no
resynchronization drops; its decoded peak was 0.388. This verifies emulator
session, packet-flow, and non-silent loopback recovery, not audible continuity or
physical WLAN behavior.

~~~powershell
adb shell am instrument -w -e pairingInvitationHex $invitationHex -e mediaHost 10.0.2.2 -e reconnectTest true -e class 'com.sonimesh.opusspike.PairedCaptureTest#reconnects_after_desktop_disconnect_without_restarting_capture' com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

To replace the listener process itself during an established capture, start
`paired-audio-lab` with `--keep-listening` and no injected disconnect, run the
same method, and stop and restart the listener a few seconds after it reports
`RESULT receiver started session 1`. On 2026-12-05, an API 37 x86_64 emulator
run on a headless emulator did this without `--require-tone`. The restarted
listener verified pairing from the invitation the app had already applied,
started a fresh media session, and decoded all 163 packets it accepted with no
late packets or resynchronization drops before the stop drain. The
instrumentation passed and observed the restored connection without a second
projection consent. An earlier run of the same procedure on that day, with a
different fixed P-256 lab key, reported three late packets and 16
resync-dropped frames in the restarted session; the cause was not investigated.
This shows that a saved lab setup survives a listener restart. It does
not establish physical WLAN reliability or audible continuity.

To check repeated short sessions, start the same listener with
`--disconnect-after-ms 2000 --disconnect-count 13` and run
`PairedCaptureTest#stops_after_repeated_short_sessions` with
`-e repeatedReconnectTest true`. The test checks that capture ends and manual
retry becomes available after the failure limit, rather than reconnecting
indefinitely. The timer starts after control negotiation and disconnects once a
receiver exists. A 2026-11-25 run observed 13 recoveries under the earlier
policy that reset the count immediately; that result does not validate the
current short-session limit. This fixture is not a product reconnect policy.

To check cancellation during the reconnect window, use the same listener and
run `PairedCaptureTest#stops_capture_during_reconnect_without_restarting_session`
with `-e reconnectTest true`. The test presses Stop after the first disconnect
is reported and checks service/admission cleanup and paired worker termination.
On 2026-11-25 this passed on an API 37 x86_64 emulator in 16 seconds. This is
loopback lifecycle evidence only.

On a normal paired stop, the capture worker is interrupted and the supervisor
gets time to drain media and request a desktop StopStream confirmation. If it is
still blocked, a background task closes the TLS socket after 3.5 seconds; TLS
socket close is kept off the service main thread because Conscrypt may write a
close-notify record. Each stop reply read has a two-second timeout, which is not
a deadline for the entire shutdown. The UI reports when the desktop did not
confirm the stop.
On 2026-11-24 an API 37 x86_64 emulator observed the retry, then completed a
paired capture after a loopback control gate opened. The software listener
authenticated 147 packets and decoded 124 frames with a peak of 0.391; it also
reported late packets and buffer resynchronizations. This does not establish
physical WLAN recovery or audible continuity.
On 2026-11-25 an API 37 x86_64 emulator passed the reconnect-and-stop test: after
the injected first-session disconnect, the listener accepted a fresh paired
session and the Android test confirmed media packet counts continued increasing
after recovery. The listener completed the session after StopStream; the Android
service exited, capture admission reset, and paired control/media worker threads
terminated. The ordinary paired-stop control test also passed. This verifies
emulator loopback service lifecycle, not physical WLAN recovery or audible
continuity.
During paired reconnects, the foreground notification reports connecting,
reconnecting, and restored states alongside transport and mute state.
The expanded capture notification also reports whether the local capture has
detected signal or two seconds of silence; this does not confirm delivery to
the desktop. Transport, connection, and sender mute remain visible alongside it.
On 2026-11-25, an API 37 x86_64 emulator paired-capture test observed signal,
silence after backgrounding the test tone, and signal again after restarting it;
the software listener completed successfully. This is local loopback evidence.
On 2026-11-25, API 37 x86_64 instrumentation moved the activity to the background
before the injected disconnect, observed the reconnecting notification, returned
through its open action, and verified the restored notification while capture
continued. The loopback listener received 188 packets and decoded 178 frames
with a cumulative peak of 0.436. This is emulator service and decoder evidence,
not physical WLAN or audible continuity evidence.
On 2026-11-25, the API 37 x86_64 startup-refusal test also verified that the
connecting notification clears after the first session starts; the listener
received and decoded 172 packets. The established-session reconnect and mute
notification tests passed separately. These are emulator loopback checks.

To verify recovery after automatic reconnect exhaustion, run the listener with
`--keep-listening --disconnect-after-ms 1000 --reject-starts 36` and invoke
`PairedCaptureTest#retries_capture_after_reconnect_attempts_are_exhausted` with
`-e recoveryTest true`. The 12 paired reconnect sessions each exercise the
listener's three StreamStart retries. The test then selects fresh screen-capture consent
through Android's system dialog and checks that manual Retry starts a new
capture. On 2026-11-25 this passed on an API 37 x86_64 emulator under the previous
11-attempt counting behavior; the desktop
listener accepted the manual session, received nine media packets, and decoded
nine frames with a cumulative peak of 0.094. This is loopback recovery and
decoder evidence, not audible playback or physical WLAN evidence.
After changing the limit to 12 actual reconnect attempts, the same test passed
with 36 injected rejections on 2026-11-25. The manual session started, but the
listener received only two silent frames and failed its tone requirement; this
run verifies the retry lifecycle, not resumed audible or non-silent media.
After extending the test to wait for signal and media, another run on the same
day passed and the listener decoded 207 frames with a peak of 0.093 before the
session completed. This is emulator loopback evidence, not physical WLAN or
audible playback evidence.
On 2026-12-07, a fresh API 37 x86_64 emulator run reached all 12 automatic
reconnect sessions and the manual Retry control. Android then reported
`Desktop receiver is not ready`, which the service uses for a retryable
StreamStart rejection. The run is recorded as a fixture failure, not as evidence
that manual retry resumed capture. The listener had consumed all 36 injected
start rejections, but the captured output does not identify the later rejection
reason; whether the listener accepted the retry and why it rejected StreamStart
remain open. A follow-up attempt could not collect emulator logs because ADB
shell requests timed out while the AVD remained listed as connected.
On 2026-12-07, the recovery case was repeated after restarting the API 37 AVD,
clearing logcat, and using a fresh listener on control port 47613 and media port
39096 with a 3-second initial disconnect delay. Android again exhausted all 12
automatic reconnect attempts and failed at manual Retry. Its fresh logcat shows
a second supervisor completing TCP, pairing, and Hello, then receiving three
`test-injected` StreamStart rejections. The listener log for that same process
records sessions 1 through 13, consumes all 36 injected rejections in sessions
2 through 13, and then remains at `READY` without recording a session 14. The
listener source shares the rejection counter across sessions, so these two
observations conflict; the failure remains unresolved and is not attributed to
the Android service or output lifecycle. No code change was made from this
inconsistent fixture evidence. The follow-up instrumentation logs each Android
control socket's local and remote endpoint and each StreamStart media session
and stream identity; the listener logs that same identity with its accepted TCP
session number. This should distinguish a missing listener accept from a
different listener process or session without changing retry behavior.
On the repeated 2026-12-07 run with those correlation logs, listener session 13
and Android supervisor `[1]` both used media session `91872ecbc0ef562a` for the
last three injected rejections. Manual retry then opened a new Android TCP socket
from `10.0.2.16:33406` to `10.0.2.2:47614` and supervisor `[2]` issued three
rejections for that same media session ID, while the listener remained at
`READY` after session 13 and recorded no session 14. The exact identity rules out
a mismatch between the logged media-session IDs, but the source of those replies
is still unknown. The instrumentation failure remains a fixture failure; no
recovery behavior change is justified until the TCP endpoint handling the retry
is identified. A subsequent monitoring attempt was invalid: the local command
used to extract `INVITATION_HEX` skipped its first hex digit, so the activity
kept its previously saved `47614` invitation while only port `47615` was
forwarded. Android then reported connection refused before the recovery case
started; that attempt provides no additional recovery evidence. With the
extraction corrected, a further API 37 run on control port 47615 reproduced the
same 12 reconnects and manual-retry failure. Host TCP sampling observed the
listener PID owning the established sockets through the automatic sessions, but
no accepted connection corresponding to Android supervisor `[2]`; Android
logged a new local socket and received the same three injected rejections. This
still does not identify which endpoint supplied those replies, so the recovery
fixture remains unresolved.
The paired listener now has a focused unit test for this injection schedule:
the initial stream does not consume a rejection, twelve reconnect sessions
consume exactly three each, and subsequent starts are no longer rejected by the
injection. Successfully started streams also emit an explicit
`StreamStart accepted session N injection_remaining M` line, making the next
end-to-end rerun distinguish accepted starts from injected or output failures.
On the same emulator, a later run stopped and restarted the test tone during
reconnect, observed both signal transitions while the reconnect status remained
visible, and then successfully retried after exhaustion. Separate normal-signal
and reconnect tests passed as well.
The corrected recovery run on 2026-12-07 reached listener session 14, which
accepted `StreamStart` after all 36 injected rejections were exhausted and entered
`MEDIA receiving`. The remaining assertion failure was in the Android fixture:
projection consent moved `LabActivity` to the background, and its lifecycle
stopped the test tone; the test then checked for resumed signal without starting a
new source for the newly authorized capture. The recovery test now explicitly
starts a fresh test tone after the manual retry capture is active before checking
signal and sent packets. This validates media resumption with an active source;
it does not claim audible playback or physical-device behavior.
After installing the rebuilt APKs on `emulator-5580`, the corrected recovery
test passed on 2026-12-07. The JUnit report was `OK (1 test)`; listener session 14
accepted the manual `StreamStart`, received 203 packets, decoded 202 frames, and
reported peak 0.096 with no media gaps, rejected packets, resynchronization drops,
or decode errors. The Android runner still prints `INSTRUMENTATION_CODE: -1` for
this successful run, so the JUnit result and listener evidence are the acceptance
signals. This remains emulator-host loopback evidence, not physical WLAN,
audible playback, or a production reconnect guarantee.

To repeat the earlier reconnect-through-gate test, start these commands in
separate terminals from the repository root (leave ADB reverse for port 47610
disabled):

~~~powershell
cargo run -p opus-codec-prototype --bin paired-audio-lab -- --bind 127.0.0.2 --host 10.0.2.2 --media-port 39094 --require-tone --status
cargo run -p sonimesh-network-simulator --bin udp-impairment-relay -- --forward 127.0.0.2:39094 --seconds 120 --delay-ms 0 --jitter-ms 0
python tools/fixtures/paired_retry_gate.py
~~~

Grant the lab's audio and notification permissions, then run the following
instrumentation with the listener's `INVITATION_HEX` in `$invitationHex`; select the entire
screen in the system consent UI:

~~~powershell
adb shell am instrument -w -e pairingInvitationHex $invitationHex -e mediaHost 10.0.2.2 -e retryGate true -e class 'com.sonimesh.opusspike.PairedCaptureTest#captures_after_refused_connection_is_retried' com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

The test sends a local UDP marker only after observing the retry status; the
gate then accepts one control connection and forwards it to the listener. This
is a test fixture, not a discovery or production reconnection mechanism.
The lab displays the usage, target bitrate, and transport requested for the
current or most recent session separately from the selectors for the next
session. Transport is shown as **ADB TCP**, **UDP**, or **paired UDP** so an
operator can distinguish the bootstrap path while diagnosing a run. This is the
requested configuration, not confirmation that capture or encoding succeeded;
it remains until the next service start and is lost if the app process ends.
On 2026-11-23, an API 37 x86_64 emulator paired-capture test requested Media
at 128 kbps, changed the next usage to Game, and recreated the activity; the
session request stayed visible and the software listener decoded 277 frames.
A separate UI test checked that the request remains after service stop. These
checks do not establish physical WLAN, audible output, or actual encoder bitrate.
**Encoded payload average** shows cumulative Opus bytes divided by elapsed
capture time, including encoder tail drain and packets later discarded locally.
It becomes available after one second, excludes packet and network overhead,
and is retained until the next capture; it is not network throughput.
On 2026-11-23, separate approximately three-second API 37 x86_64 emulator tone
captures reported 60 kbps for a 64 kbps target and 121 kbps for a 128 kbps
target. These short-run encoded-payload averages include startup and tail time;
they are not physical-device, network-throughput, or audio-quality measurements.
On 2026-11-23, separate API 37 x86_64 emulator paired-capture runs selected 64
and 128 kbps and decoded 154 and 150 frames respectively on the software
listener, with peaks 0.100 and 0.093. These are interoperability checks, not
actual bitrate, quality, physical-device, or latency measurements.
The Android lab checks each encoded Opus packet's duration header before sending
it. A packet that does not describe 20 ms ends capture with an encoder message;
if found during stop drain, the incomplete-tail warning is shown instead. This
does not validate the entire Opus payload or prove a device is compatible.

During lab capture, **Sender gain** adjusts the encoded signal from 0% to 200%
in 5% steps. It starts at 100% for each capture; boosts can clip, and mute still
silences the sender. Android system volume and desktop receiver gain are
independent. **Reset sender gain to 100%** restores unity gain during capture.
Gain changes ramp over one 20 ms frame; muting is immediate for newly encoded
frames and unmuting ramps from silence after a muted frame is accepted. The
signal indicator observes capture before this adjustment.
The lab displays how many encoder-accepted frames were clipped by sender gain
and includes the total in copied or shared evidence. The count resets for each
capture and remains visible after it stops; it cannot detect clipping already
present in the source or introduced later in the audio path.
The clipped and accepted frame counts in the last completed approximately one-second interval are shown separately, so
the operator can see whether clipping continues after changing gain. The last
interval remains visible after stop; it is not a live post-stop measurement.

**Keep audio playing on this phone** is off by default and is remembered in the
app's private preferences for the next capture. While capturing, the phone then
also replays each captured 20 ms frame locally instead of staying silent. The
copy is taken before sender mute and gain, which apply only to the desktop
stream, and follows the phone's media volume. The local stream is marked as not
capturable, so the copy is not captured and replayed again; at most five
unpublished frames (100 ms) are kept, and an older frame is skipped when phone
playback falls behind. The copy is delayed by capture and playback buffering,
so phone audio and video are not synchronized; the delay has not been measured.
If phone playback fails, the screen reports it and desktop sending continues.
**Phone audio** shows the state and, while playing, the played duration; copied
or shared evidence includes the last known state. Host tests cover the bounded
frame hand-off and the status text.
On 2026-12-05, the `keeps_phone_audio_playing_without_feedback` instrumentation
on an API 37 x86_64 emulator enabled the option during a paired tone capture.
Phone playback reported playing with an advancing played-frame count, capture
fell silent again after the tone stopped, and capture detected the restarted
tone. The software listener decoded 255 packets with a 0.094 peak and no late
packets or resynchronization drops. A headless emulator has no speaker, so this
does not establish audible phone output, the phone delay, or behavior on a
physical device.

**Last local send interval** reports packets successfully sent by the local
sender in the latest completed sampling interval, which is at least one second
and displays its actual duration. It can show zero while capture continues
during reconnection. It remains visible after stop and resets for a new run;
it does not establish desktop receipt or audible playback. Sampling occurs in
the capture loop, so a blocked loop cannot update this indicator.

**Sender queue drops** counts encoded packets discarded locally when the bounded
sender queue is full, for the current or most recent capture. It does not count
network loss or confirm playback; it resets when the next capture starts.
On 2026-11-23 an API 37 x86_64 emulator run verified that the count is visible
during paired capture and remains visible after stop; the software listener
decoded 151 frames with a 0.094 peak. A separate recreation test restored a
synthetic count. Neither run injected sender-queue congestion.
**Media packets sent** counts packets successfully written to the selected TCP
or UDP sender. Compare it with sender queue drops when diagnosing the lab; it
does not prove network delivery or desktop receipt and is retained after stop.
The lab foreground service holds a partial CPU wake lock until the service is
destroyed so it can be evaluated with the screen off. Physical-device screen-off
continuity and power consumption remain unmeasured.
During an active lab capture, **Mute sending** replaces subsequent encoder input
with silence while capture, the connection, and capture-signal observation continue.
The activity places **Stop capture** and **Mute sending** near the session status,
ahead of the connection setup fields, for use during an active session.
**Start paired UDP capture** is also near the status so a restored lab setup can
be started without scrolling; it uses the current setup and the normal capture
consent flow. Review the address and invitation when the listener changes.
The **Start test tone**/**Stop test tone** control is in the same area so an
operator can create or stop a known capturable source without scrolling.
If the selected output cannot create an `AudioTrack`, the lab keeps the control
ready for another attempt and reports that the test tone is unavailable on the
device instead of crashing the activity. It tries common 48 kHz and 44.1 kHz
stereo/mono formats before reporting that failure.
After a capture service finishes, including after a desktop connection or capture
failure, it also shows **Retry capture with current setup** near the same status area. The
button appears after cleanup completes and shows the transport it will reuse,
even if the activity was closed and reopened in the same process. It uses the
current setup fields and selectors, then requests any required permission or
screen-capture consent again;
starting a new session hides the retry action.
On 2026-11-25, API 37 x86_64 instrumentation changed the bitrate target from
96 to 64 kbps after reconnect exhaustion and verified the retried paired session
used the new selection. The loopback listener decoded 205 frames with a peak of
0.108. This does not establish physical WLAN or audible playback.
Unmute resumes captured audio without a new consent session. Audio already encoded,
in transit, or buffered at the receiver can still play briefly after muting; this
control is not an immediate stop. It resets when the session ends.
The foreground notification also offers **Mute sending** or **Unmute sending**;
its action and the activity switch reflect the same service-owned state.
While muted, its transport text also says **Sending muted** and returns to the
normal transport text after unmuting.
On 2026-11-24 an API 37 emulator invoked these notification actions while paired
with the software listener and checked synchronization with the activity switch,
including activity recreation. The listener observed peaks near 0.093 before
muting, zero across six reported intervals while muted, and about 0.094 after
unmuting; it reported 654 packets, 7 late packets and 8 resync drops. A separate
test returned to capture from the notification. These checks invoked notification
intents programmatically and do not establish drawer presentation, physical WLAN,
or audible playback.
On 2026-11-24, an API 37 emulator paired with the software listener, continued
sending packets while muted, retained the switch state after activity recreation,
and unmuted and stopped. With `--signal-status`, the listener reported decoded
peaks of 0.094–0.102 before mute, `0.000000` across five one-second windows of
50 decoded frames while muted, and about 0.094 after unmute. A host test also
checks selection of the silent encoder input. These observations do not establish
physical-device behavior or audible output.
On Android 13 and newer the lab requests notification permission before screen
capture consent, so the capture notification and its stop action can appear in
the notification drawer. If permission is denied, enable it in app settings
and retry; capture does not start. The notification opens the lab activity.
Its body identifies the selected transport, and its subtext updates once per
second with the elapsed capture duration while the service is running; the
duration remains visible after leaving the activity until the service stops.
On 2026-11-23, an API 37 emulator rejected notification permission, retried and
granted it, then reached screen-capture consent. A separate paired capture
granted permission during startup, returned through the notification, and decoded 182 frames in
the software listener; this does not verify physical notification presentation.
On 2026-11-23, an API 37 x86_64 emulator test returned home during paired
capture, invoked the published notification's content action, observed the
active capture screen, and stopped normally; the software listener decoded
163 frames with a 0.094 peak. The test invoked the notification action directly;
notification-shade presentation and physical-device behavior remain unverified.
For an emulator check, run the paired capture instrumentation with the method
`keeps_service_active_while_screen_is_off` and the listener's `--status` option.
The test checks that the screen remains off and the service remains present;
check listener status separately for media progress. On 2026-11-23 an API 37
x86_64 emulator with ADB-reversed control and emulator UDP remained noninteractive
for eight seconds; a listener update during that interval reported 224 decoded
frames and a 0.095 PCM peak. The system power log showed the lab wake lock being
acquired and released after stop. This is not a physical-device, power, listening,
or latency result.
When the encoder temporarily cannot accept a complete capture frame, the lab
retains it and continues polling output. It pauses briefly if neither side can
progress; after two seconds without accepting that frame, it stops the session
and asks the user to retry. Capture continuity during codec stalls is not
guaranteed because the platform capture buffer can overflow.
If the desktop disappears during capture, the lab stops when it observes a
control-channel closure or a UDP send failure. The first observed failure is
shown; check the listener and network, then start a fresh capture. UDP send
success alone does not prove that the desktop is reachable. On 2026-11-23 an
API 37 x86_64 emulator reported a UDP send failure and stopped after the desktop
listener process was terminated; a subsequent separate instrumentation run with
a restarted listener, its new SPKI, and fresh consent decoded 153 frames with a
nonzero PCM peak. This does not demonstrate automatic reconnect or physical WLAN.
**Stop capture** requests the desktop to stop the stream. This mode uses the
same fixed public lab invitation and ADB-reversed control connection. The
Android sender first gives its encoder a bounded opportunity to flush pending
packets, padding a partial final PCM frame with silence, and then gives its
bounded UDP queue a short time to drain before requesting stop. The waits and
desktop tail drain are best effort, so
network loss or slow shutdown can still truncate audio. The Android encoder tail
drain continues its bounded wait when the capture worker
has been interrupted for stop, and restores the thread's interrupt status after
the drain; this does not guarantee delivery of the final packet.
The foreground service stays in a stopping state until this cleanup completes;
repeated start requests during that interval are ignored. A stalled control
reply can delay completion until the control command times out. The Android
lab reports when capture has stopped locally but the desktop did not confirm
the stop; in that case check or restart the listener before trying again.
The isolated codec tail check can be run after installing the lab and test APKs:

~~~powershell
adb shell am instrument -r -w -e class com.sonimesh.opusspike.EncoderTailDrainInstrumentedTest com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

On 2026-11-23 this passed on an API 37 x86_64 emulator: the tail-drain helper
observed encoder end-of-stream and at least one audio packet. It did not check
the final packet's content, the capture service, network delivery, or a physical
device's codec. On 2026-11-25 the helper also reached end-of-stream with a
pending thread interrupt on an API 37 x86_64 emulator; this was an isolated codec test.
The lab activity also ignores repeated start requests while permission or screen
capture consent is pending, or while its service is active or stopping. It shows
a brief message without replacing the current session status. Once
the service finishes, starting again requests fresh screen-capture consent.
If **Stop capture** is used while a permission or consent request is pending,
the lab cancels that start and ignores its eventual result. Close the system
dialog before starting another capture.
Copied or shared Android lab evidence includes the last known sending-mute
state. It is retained after a session stops and starts off for each new session;
it does not record the full mute history.
The desktop defaults to a software PCM check. On Windows, add `--features playback`
before `--` and pass `--play` after it to use the default output device; add
`--select-output` to choose a device. `--require-tone` checks decoded audio,
not whether it was audible. Output callback counts are not a listening test.
On 2026-11-26, API 37 x86_64 paired-capture instrumentation passed with Windows
default playback and background default-device checks enabled. The listener
received 163 packets, decoded 139 frames with a 0.384 peak, and reported 533
output callbacks, no output errors, 21 PLC decisions, 16 late packets, and eight
resynchronization drops. This emulator run did not switch the default device or
verify audible playback, physical WLAN, or latency.
For controlled network experiments, `--startup-buffer-ms` selects the initial
wait after the first packet, in 20 ms steps from 0 to 120 ms (default 60 ms).
Zero removes the fixed wait; adaptive playout may still gate decoding. A shorter
wait can increase concealment when packets arrive late.
The same wait is used after output recovery or decoder resynchronization. This is
a fixed startup delay, not an adaptive jitter target or an end-to-end latency
measurement; a longer wait can overflow the bounded packet buffer under bursts.
With `--control`, the console command `buffer N` changes that wait while the
listener runs, in the same steps. The listener reads the value each time playout
is armed, so a change applies at the next start, output recovery, or
resynchronization and leaves a running stream's schedule unchanged. Each
accepted console command is answered with one `CONTROL` line that then ends in
`startup_buffer_ms N`; a rejected value prints the usage and keeps the previous
value. On 2026-12-05, a Windows process test started the listener with 0 ms,
sent `buffer 80`, and read 80 ms from its status and stop reports. This is not
evidence of latency or audio quality.
On 2026-11-25, `PairedCaptureTest#captures_tone_after_pairing_and_stops` passed
on the API 37 x86_64 emulator with `--startup-buffer-ms 0` and fixed playout.
The Windows software listener received 141 packets, decoded 140 frames, and
reported a 0.113 peak, 15 PLC decisions, and one late packet. This single run
does not compare configurations or establish physical WLAN, audible quality, or
end-to-end latency.
After a delayed playout decision the lab skips missed frame deadlines and waits
at least 10 ms before another decision. This bounds catch-up pacing; it does not
prevent loss caused by a host stall or establish physical audio continuity.
On a normal stop, `RESULT schedule` reports the number of live playout
decisions, decisions at least one frame late, and the maximum lateness in
microseconds. These measure the lab loop against its own deadlines, exclude
the stop drain, and do not measure packet arrival time or physical playback.
On normal stop, `RESULT resync` reports up to the first eight live jitter-buffer
resynchronizations: the number of buffered frames discarded, the interval since
the preceding receive-loop iteration, and the age and lateness of the most recent
playout decision when available. A total event count indicates omitted events.
For each event the report also includes its packet number within the current
receive-loop batch and the interval since the previous admitted packet was
observed by that loop. These are application polling observations, not kernel
arrival timestamps or proof of the sender's pacing.
The Android lab's copied evidence separately counts intervals under 10 ms between
completed packet sends and all observed send intervals in the capture run. This
can help compare sender-side bursts with the desktop's poll observations, but
does not measure when the receiver or network obtained each packet.
On 2026-11-25 an API 37 x86_64 emulator paired-probe run reported 88 intervals
under 10 ms out of 438 at the sender. The desktop saw one resynchronization,
with a 4,985 µs previous packet observation gap, eight dropped frames, and three
late packets. The probe was detected. This single run does not establish that
the observed sender intervals caused that particular resynchronization.
These observations are captured in memory and printed after the stop drain; they
exclude resynchronizations during that drain. Loop intervals are not packet
arrival times, and a nearby delay does not establish why a resynchronization
occurred.
On 2026-11-25, an API 37 x86_64 emulator paired-probe run decoded 391 frames,
detected the probe, and reported 16 late packets and 32 resynchronization drops.
All four recorded resynchronizations occurred on the first admitted packet in
their receive-loop batch, with previous observed packet gaps of 1,465–9,903 µs.
The loop had no decisions at least one frame late. This single run demonstrates
the new observations but does not locate the source of the short intervals or
establish a physical-network result.
On 2026-11-23, two separate API 37 x86_64 emulator sessions exercised the new
report with ADB-reversed control and software output. The notification-return
test decoded 192 frames, with zero resynchronizations and no frame-late
decisions among 196 (maximum lateness 13,208 microseconds). The screen-off test
decoded 408 frames, with zero resynchronizations, two late packets, and no
frame-late decisions among 414 (maximum lateness 7,187 microseconds). Both
instrumentation tests passed. These runs verify the zero-event report only;
they do not verify nonzero event details, explain earlier drops, or establish
physical WLAN or audible playback behavior.
In one 2026-11-23 API 37 emulator software session, the notification-return
capture test completed with 193 live decisions, one at least 20 ms late, and
26,122 microseconds maximum lateness; the listener decoded 177 frames and
reported 5 late packets and 8 resynchronization drops. This single uncontrolled
run confirms the observation path, but does not correlate the late decision
with the drops or identify their cause.
On 2026-11-23, separate API 37 emulator sessions completed with the revised
schedule: fixed mode decoded 199 frames with 8 resynchronization drops;
adaptive mode decoded 160 frames with 16 drops. Both reported zero late packets.
These short, uncontrolled software runs do not establish a before/after
improvement or identify the causes of the remaining drops.
Add `--signal-status` for one-second decoded-frame counts and peak amplitude
for each interval; an interval without decoded frames reports `peak none`.
This signal observation is before output gain and excludes packet-loss concealment;
it does not establish audible playback. The existing cumulative status is unchanged.
Add `--status` to print packet counts, decode counts and peak, jitter occupancy,
and output recovery state at session start and every five seconds afterward. This can help
distinguish missing media from decoded silence; counts and peak are cumulative
for the session, and they do not prove audible output. On a normal stop, the
listener emits a final snapshot after its tail drain. The desktop probe shows
late-packet and jitter-resynchronization dropped-frame counts alongside the other
observations; these identify different causes of missing frames, not the cause
of network delay. An older listener omits these values and the probe hides them.
The media-arrival observation distinguishes waiting for the first accepted
packet, a packet received within the last two seconds, and a longer gap after
reception. State changes are reported as the listener observes them; the probe
polls its listener snapshot once per second. A gap can have several causes and does not by itself establish that
the sender, network, or listener is responsible. Older listeners omit it.
On a normal stop, the listener also reports the number and longest duration of
observed gaps of at least two seconds between increases in the authenticated
packet counter. The listener polls that counter, so these are not exact packet
arrival timestamps.
The final gap ends when the stop snapshot is taken, after the tail drain; time
before the first packet is excluded. These are listener observations, not a
measurement of audible interruptions, and abnormal termination has no final
summary.
On 2026-11-23, an API 37 emulator and software listener reported 7 late packets
and 24 resynchronization drops in both the final status and result; 174 frames
were decoded. This does not characterize physical WLAN or audible playback.
The probe retains the most recent session's observations while waiting; if a session fails before
a final snapshot, it labels the retained values as the last update. A new client
attempt clears the prior observations. When its view reloads, the probe checks
for an existing listener and resumes its status updates. Settings shown in a
restored view apply to the next start and may differ from the running listener,
except the startup buffer, which shows and adjusts the running listener's value.
The probe stores the host fields, selected output index, startup buffer,
fixed/adaptive choice, and automatic start choice in browser storage so a page
reload keeps the operator's last lab setup. Values are length- and enum-bounded;
malformed storage is ignored, and no invitation or session secret is stored
there.
**Start the listener when this window opens** uses the saved setup to start the
listener once per window, after the output list has loaded. It does nothing
when a listener already runs or the saved output is unavailable, and it does not
repeat a failed automatic start; use **Start listener** to retry.
**Reset lab settings** turns it off.
Use **Reset lab settings** to remove that browser entry and return the host,
output, buffer, and playout controls to their defaults without changing a
running listener. The probe also remembers the last listener-confirmed volume
and applies it before the next listener accepts a client. Resetting lab settings
returns that startup volume to 100%; mute is not saved. If browser storage is
unavailable, the preference lasts only while this probe view remains open.
If the listener process exits unexpectedly, the probe also retains the last
observations it had received; they can be incomplete. Starting a new listener or
stopping it explicitly clears them.
If a start or stop request fails, the probe checks the listener's current state
again; while that check is unavailable, it retries and keeps listener controls
disabled until the state is known.
Add `--control` alongside `--play` to adjust playback from the listener console:
enter `volume 0` through `volume 100`, `mute`, or `unmute`. These local settings
survive output recovery and successive sessions while the listener is running.
When system-default output is selected, a reported output fault causes the paired
listener to retry with the current default endpoint and its current format. A
specific selected endpoint is re-probed by its original ID before each new
session and retried using its newly probed default format after a fault;
unavailable endpoints remain in recovery. An active stream that
uses the system default also checks for a changed default endpoint or format at
most once per second and recreates the output when either changes, including a
format change on the same endpoint. A failed default query leaves the existing
output running; a failed switch enters the normal retry path. Default-device
queries run on a background worker, so a slow query does not block media polling.
This is software-tested experimental behavior; physical device removal and audible
continuity across a switch remain unverified.
Silence can
reflect the source or platform capture policy. Other audio-lab modes below use
their separate ADB bootstrap. Remove the reverse mapping when no longer needed.

For a manually addressed controlled network, run the desktop listener with
`--bind <desktop-local-IPv4> --host <desktop-reachable-IPv4>` after `--`.
In the desktop output probe, entering the Android device's IPv4 address and
choosing **Suggest desktop address** asks the operating system which local
address it would route to that device. Review the suggestion before starting;
VPNs, routing changes, firewalls, or client isolation can still prevent access.
The suggestion does not send a packet or verify connectivity. Manual entry and
the separate ADB reverse configuration remain available.
Alternatively, **List desktop addresses** displays Windows-reported local IPv4
addresses for explicit selection without entering the Android address. The list
may include VPN and virtual adapters; choose an address reachable from Android.
It examines at most the first 256 host entries; enumeration does not verify
connectivity.
The bind address applies to TCP port 47610 and UDP port 39093; the host is the
exact address placed in the pairing invitation. Enter that same host in the
Android **Paired control IPv4** field, and the reachable desktop IPv4 in the
UDP address field. When both addresses are the same, use **Use UDP address for
control** in the lab app to copy it; the fields remain independent for ADB
reverse. Configure the host firewall as needed for this lab. No ADB
reverse is needed for this mode. The fixed public invitation is a test fixture,
not persistent trust; do not expose this lab outside a controlled network.
For an emulator, `--bind 0.0.0.0 --host 10.0.2.2` and `10.0.2.2` in both
Android fields exercise its host routing. A wildcard bind listens on all local
interfaces. This is not evidence of physical WLAN interoperability.

Add `--keep-listening` to accept successive sessions without restarting the
desktop listener or changing its displayed pin. It handles one client at a time;
each connection uses a fresh pairing exchange and media session. An unsuccessful
session returns to listening. The desktop probe keeps a completion or failure
notice and any available observations while waiting for the next client. This
notice does not identify the cause of a failure. Stop the listener
with Ctrl+C. To exercise two
successive synthetic sessions, run the instrumentation method
`PairedAudioInteropTest#pairs_twice_with_continuous_listener` with the listener
in this mode and the same `pairingSpkiHex` and optional `pairingHost` arguments.
After an established connection drops, the paired lab attempts to reconnect
without ending capture or requesting projection consent again. Keep the desktop
listener running with `--keep-listening`; a listener that has exited cannot
accept the reconnect. The Android status reports recovery attempts and whether a
new paired media session was established.
Every listener status line is flushed as it is emitted, including `READY`,
`MEDIA`, `OUTPUT`, and periodic `STATUS` lines. A wrapper process can therefore
consume the listener's stdout as a live event stream instead of waiting for the
session to finish. The Tauri probe forwards those lines through a bounded
128-event channel and applies backpressure when snapshot polling is delayed, so
state transitions stay ordered instead of being silently dropped; the reader
exits when the probe closes the channel. The probe also retains the latest 32
`READY`, `RESULT`, `MEDIA`, and `OUTPUT` transitions in arrival order for quick
session diagnosis; periodic `STATUS` counters remain in the metrics view.

On 2026-11-22, a malformed TLS handshake was followed by two successful API 37
emulator sessions against one continuously running Windows listener using CPAL.
Both authenticated 100 packets; the first decoded 92 after eight jitter
resynchronization drops, and the second decoded 100. They recorded 593 and 261
output callbacks respectively, with no reported stream errors or oversized
callbacks. This verifies software recovery and callback activity, not listening
quality or physical-device recovery.

On 2026-11-22, API 37 x86_64 emulator tests using that direct host route and no
ADB reverse authenticated and decoded 100 synthetic frames (peak 0.250), then
captured the test tone and decoded 155 frames (peak 0.099). A separate default
loopback run injected a malformed UDP datagram during synthetic playback: the
receiver rejected one datagram and decoded all 100 authenticated frames.
These are software and emulator observations, not physical or listening results.
On 2026-11-22 an API 37 x86_64 emulator completed the paired interactive
capture flow using the app's test tone and system screen-capture consent. The
desktop acknowledged start and stop and decoded 145 frames at a software peak
of 0.095. No physical-device or hardware playback result was recorded.
With the optional Windows output enabled, the same emulator capture test on
2026-11-22 decoded 138 frames at a decoded peak of 0.093 and recorded 458 CPAL
callbacks, zero stream errors, and zero oversized callbacks. Audible output was
not independently checked; this is not a physical-device or latency result.
On the same date, the capture test also passed after adding control-connection
polling: a normal stop released the capture service and the desktop decoded 142
frames. A separate test used a local TCP proxy to close only the Android side
of the control connection while leaving the desktop UDP receiver running; the
app displayed the connection-ended status and released its capture service.
Stopping the desktop outright can instead surface a UDP send error first. A
silent network partition remains undetected until an operation reports failure;
these emulator checks do not establish physical-network behavior.

After changing the paired lab's 20 ms scheduler to advance from its previous
deadline, two synthetic-tone emulator runs each authenticated 100 packets. One
decoded 92 frames after jitter resynchronization discarded eight buffered frames;
the other decoded 100 with no resynchronization drops. Both reported peak 0.250.
These counters explain the difference in these two runs, not the earlier runs;
the cause of the resynchronization itself remains uncharacterized. A separate
playback-capture run decoded 156 of 156 authenticated packets, recorded 486 CPAL
callbacks and no stream errors or oversized callbacks. These results are not
evidence of audible quality, physical-network performance, or latency.

The synthetic sender schedules its first packet when the encoder actually
produces it, then targets a 20 ms cadence. After falling a full
frame behind, it rebases instead of emitting a catch-up burst. This keeps the
fixture's pacing representative of a live source; it does not simulate network
jitter or prove a physical sender's timing.
After this adjustment, three API 37 emulator/desktop loopback runs each
authenticated and decoded 100 packets with zero late packets and zero jitter
resynchronization drops; each reported peak 0.250. This small sample supports
the fixture change but does not establish the cause of earlier drops or qualify
long-running behavior.
The synthetic paired-audio instrumentation accepts `-e mediaPort PORT` to send
to an alternate listener or relay port; it defaults to 39093, matching capture.
This only selects the destination and does not configure the relay or listener.

On 2026-11-23, a direct API 37 emulator run using a freshly generated invitation
payload completed one synthetic session with 100 authenticated and decoded
packets, zero rejected packets, and zero decode errors. The same payload then
completed two successive sessions against one `--keep-listening` listener with
the same counters. This verifies the imported-payload and continuous-listener
lab path; it is not production pairing or physical-network evidence.

On 2026-11-23, the same imported payload drove the Android capture service
through screen-capture consent, paired startup, synthetic test-tone capture,
and normal stop. The listener authenticated and decoded 151 packets with zero
rejections, late packets, resynchronization drops, or decode errors, at a
software peak of 0.095. This is emulator loopback evidence and does not qualify
physical capture or audible output.

On 2026-11-24, the `resumes_after_media_pause` instrumentation test completed
against one continuously running listener after the listener moved its bounded
receiver and retry state off the control thread stack. The API 37 emulator sent
100 authenticated packets; the listener decoded 100, observed the intentional
media interruption and resumption, and reported six PLC frames with zero
rejections, late packets, or decode errors. This is a software/emulator loopback
check and does not qualify physical-network or audible-playback behavior.

This isolated test encodes a synthetic 48 kHz stereo tone with Android
MediaCodec. It writes only synthetic audio to the spike application's external
files directory; it does not use capture or networking. With a single selected
emulator or device, from `apps/android` build and install the test APKs, then
run the instrumentation directly (the Gradle connected test removes its data):

~~~powershell
./gradlew.bat :opus-spike:assembleDebug :opus-spike:assembleDebugAndroidTest :opus-spike:lintDebug
adb install -r opus-spike/build/outputs/apk/debug/opus-spike-debug.apk
adb install -r opus-spike/build/outputs/apk/androidTest/debug/opus-spike-debug-androidTest.apk
adb shell am instrument -w com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
adb pull /sdcard/Android/data/com.sonimesh.opusspike/files/tone.opusframes "$env:TEMP/sonimesh-tone.opusframes"
~~~

From the repository root, run `cargo run -p opus-codec-prototype --bin
android-interop -- "$env:TEMP/sonimesh-tone.opusframes"`. The desktop checker
requires 100 decodable 20 ms packets and a non-silent finite output. The fixture
uses big-endian 32-bit packet lengths followed by raw Opus packets; it is not a
product wire format. The API 37 x86_64 emulator produced 100 packets and 96,000
samples per channel with peak 0.250 on 2026-11-22. Other devices and capture
behavior remain unverified.

To check the latency probe through Android MediaCodec, run the specific
instrumentation test after installing the same APKs:

~~~powershell
adb shell am instrument -w -e class 'com.sonimesh.opusspike.OpusInteropTest#encodeLatencyProbeForDesktop' com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner
adb pull /sdcard/Android/data/com.sonimesh.opusspike/files/latency-probe.opusframes "$env:TEMP/sonimesh-latency-probe.opusframes"
$env:SONIMESH_ANDROID_PROBE_FIXTURE = "$env:TEMP/sonimesh-latency-probe.opusframes"
cargo test -p opus-codec-prototype --test latency_probe android_mediacodec_probe_remains_correlatable -- --ignored --nocapture
~~~

Run the cargo command from the repository root. The fixture contains only the
synthetic probe and can be removed after the check. On 2026-11-25 the API 37
x86_64 emulator produced 150 packets; desktop decoding and correlation found a
312-sample offset. This is a codec interoperability result, not an end-to-end
latency measurement or evidence of capture, networking, or physical playback.

For a paired capture experiment, start `paired-audio-lab --check-probe` with
the usual pairing and address options, start capture, play **Play latency
probe**, wait for playback to finish, then stop capture. The listener checks
the first 30 seconds of decoded stereo audio (averaged to mono) in memory after
stop and exits unsuccessfully if it cannot find a distinct correlation. It does
not write an audio file. This option is single-session and cannot be combined
with `--keep-listening`; the sample window can contain other capturable audio.
On 2026-11-25 two API 37 x86_64 emulator loopback runs included one successful
detection and one failure; both reported late packets and jitter resync drops.
The successful run had 171 PLC decisions. These checks are not proof of stable
delivery or a physical latency measurement.

For the interactive capture-to-desktop lab, build and install `:opus-spike`'s
debug APK, connect one device through ADB, and run from the repository root:

~~~powershell
adb reverse tcp:39091 tcp:39091
cargo run -p opus-codec-prototype --features playback --bin android-live -- --play
~~~

Alternatively use `--check` without the playback feature to render into a
software check. Open **SoniMesh audio lab**, select **Start ADB capture**, grant
audio permission and fresh screen-capture consent, and play an eligible media
source. **Start test tone** provides a local synthetic source; its button changes
to **Stop test tone** while it plays. The tone continues across activity
configuration recreation and is released when the activity finishes. **Stop capture**
or the notification action ends the stream. Restart the desktop listener for
each session. Remove the ADB mapping afterwards with `adb reverse --remove
tcp:39091`. Select the device with `adb -s SERIAL` if several are connected.

The service captures 48 kHz stereo PCM, encodes using the experimental
`:audio-encoder` MediaCodec module, and sends
length-prefixed Opus packets through an eight-packet queue (dropping the oldest
when full). Android connects to its own loopback and ADB forwards to a listener
bound to desktop loopback. The desktop decodes off the output callback and uses
the existing bounded PCM output source. A five-second read timeout ends a stalled
session. This is an unauthenticated ADB lab transport, not the product media
protocol or a WLAN receiver. Do not expose its port through a network tunnel.
Silent output can reflect source silence or platform capture policy; it does not
identify the cause. The lab currently lacks reconnection and device switching.
The encoder's device test can be run separately with
`./gradlew.bat :audio-encoder:connectedDebugAndroidTest` on an available device;
building its test APK alone does not exercise MediaCodec.

On 2026-11-22 an API 37 x86_64 emulator captured the lab tone and sent 588 frames
to a Windows software render check, with decoded and rendered peaks of 0.093;
stopping capture ended the stream and removed the service. After the lab UI was
adjusted for system insets, a repeat produced 448 frames with decoded and
software-render peaks of 0.095. A separate playback
run produced non-silent decoded audio and 8,964 output callbacks with no stream
errors. No human listening confirmation or physical latency measurement was
recorded, and these runs do not establish physical-device or WLAN behavior.

For the protected UDP lab, use a separate ADB reverse mapping:

~~~powershell
adb reverse tcp:39092 tcp:39092
cargo run -p opus-codec-prototype --features playback --bin android-udp-lab -- --play
~~~

Either playback command also accepts `--select-output` after `--play`. Choose
an enumerated output before starting capture; pressing Enter selects the system
default. The chosen device and its format are fixed for that lab session. An
unavailable device or unsupported default format ends startup. The UDP lab
retries the selected output after a reported runtime fault; the ADB TCP lab
still ends on an output fault. This does not switch to a different device.

Choose **Start UDP capture** and fresh capture consent. Use `--check`
without `--features playback` for the software render check. Android generates
a new random lab secret and sends it over the ADB connection; the media packets
use ADR 0005 and the emulator's host alias to reach desktop UDP loopback port
39093. The desktop uses its protected receiver, jitter buffer, decoder worker,
and PCM output endpoint. The bootstrap is not authenticated pairing. Remove the mapping with `adb reverse --remove
tcp:39092` when finished.

For a controlled physical-device network experiment, keep ADB connected for the
bootstrap and choose the desktop's IPv4 address in the Android lab. Pass the
same local address to the desktop command with `--bind <desktop-ipv4>`; the UDP
listener uses port 39093. `--bind 0.0.0.0` explicitly listens on all IPv4
interfaces. Without `--bind`, it listens on loopback only. The Android default
`10.0.2.2` is the emulator host alias, not an address for a physical phone.
Windows firewall rules and Android local-network access may need attention on a
physical device. This ADB-assisted lab is not product discovery or pairing.
The Android lab remembers the last valid UDP destination on this device. Add
`--repeat` to the UDP command to wait for another session after a capture stops
or fails; each session uses a fresh secret and requires new capture consent.
Press Ctrl+C to stop the listener. In playback mode the output chosen at startup
is reused for subsequent sessions; restart the command to choose another output.
Add `--control` to accept `volume 0` through `volume 100`, `mute`, and `unmute`
on standard input while the UDP lab runs. Volume is a linear attenuation
percentage. Changes also apply to subsequent `--repeat` sessions; EOF stops
accepting commands without stopping audio. In `--check` mode the setting affects
the software render check. Select an output before entering control commands.

The lab screen shows connection and capture status, including a desktop
connection failure or disconnect and a stopped projection. Status is kept in
memory while the lab process remains alive; it is not a persistent session log.
After two seconds of silent captured frames it also reports that no capturable
audio was detected, with possible causes; a later non-silent read restores the
capturing status. This reflects capture input, not delivery or audible playback.

On 2026-11-22 the API 37 x86_64 emulator passed the published Android-to-desktop
media crypto vector. In a capture run the desktop processed 502 authenticated
packets, decoded 499 frames, concealed one frame, and rendered a peak of 0.094.
In a separate playback run it processed 519 packets, decoded 491 frames,
concealed 28 frames, and recorded 1,112 output callbacks with no stream errors.
The processed counts in those runs include any packets later rejected by jitter
admission; the updated command reports late packets separately. These short runs
do not establish audio quality, stable scheduling, physical WLAN, or listening
results. The laboratory's fixed 20 ms scheduler and clock drift still need work.

The original scheduler advanced through an empty jitter buffer and could then
classify subsequent packets as late. After changing it to wait for buffered
data, a further software run admitted 602 packets, decoded 600 frames, reported
zero late packets and zero concealed frames, and had 13 empty ticks. The render
peak was 0.093. A real sequence gap still invokes concealment in the regression
test. This single short run does not establish long-term clock stability.

On 2026-11-22 an emulator run selected a non-default Windows output: the UDP
lab admitted 492 packets, decoded 484 frames, observed one resynchronization
and 38 empty ticks, and recorded 1,150 callbacks with no stream errors. A
separate ADB TCP run on that endpoint decoded 394 frames with a 0.117 peak and
recorded 919 callbacks with no stream errors. Neither run included a human
listening assessment or a physical latency measurement.

A subsequent API 37 emulator run entered the desktop's network-interface IPv4
address and bound the UDP receiver to that address. It admitted 417 packets,
decoded 412 frames, had three empty ticks and no late packets or resynchronizations,
and reached a software-render peak of 0.096. This used an emulator and does not
establish physical-device WLAN behavior.

On 2026-11-22 an API 37 x86_64 emulator ran two successive UDP capture
sessions against one `--check --repeat` desktop process, granting new screen
capture consent for each. The sessions admitted 338 and 371 packets, decoded
335 and 368 frames, and reached software-render peaks of 0.097 and 0.100;
both reported zero late packets, resynchronizations, concealed frames, and empty
ticks. The listener returned to waiting after each stop. This short ADB-assisted
emulator run is not physical WLAN, listening, or latency evidence.

When a local SDK is missing one of those components, install the same set the
Android CI job installs before running the Gradle commands:
`sdkmanager "platform-tools" "platforms;android-36" "platforms;android-37.0" "build-tools;35.0.0"`
(after accepting the licenses). Android Gradle Plugin 8.13.2 defaults to Build
Tools 35.0.0, so a missing local build-tools component fails the build even
when the platforms packages are present.

### Windows desktop output probe

For a local controlled-network experiment using the main desktop window, run
`tools/build-controlled-lab.ps1` from PowerShell on Windows. It builds the web
assets, release desktop shell, playback-enabled release lab listener, and the
Android lab debug APK; a new directory under `target/controlled-lab/` contains
the two adjacent Windows executables, APK, and setup notes. It never publishes
the files. Install the APK on the test device, start the desktop executable,
and use the paired lab panel. The build needs the toolchains above, WebView2,
installed desktop npm dependencies, and an Android SDK. CMake 4 requires the
`CMAKE_POLICY_VERSION_MINIMUM=3.5` setting described above. This is not a
signed installer or a public beta: the listener uses a public lab identity and
the main production pairing and receiver are not connected.

On 2026-12-07, an API 37 x86_64 emulator ran the
`emulator_capture_updates_real_listener_snapshot` integration test with the
APK from this kit and a copy of its release listener adjacent to the compiled
test executable. The test observed decoding, applied an 80 ms startup buffer,
and switched to a non-default Windows output while decoding continued. It used
ADB reverse for the control connection. This checks the packaged Android and
listener binaries together; it does not exercise launching the listener from
the desktop window, verify audibility, or establish physical-network behavior.

The isolated Tauri prototype displays the Windows output endpoints and default
formats returned by the CPAL adapter, and can play a short test tone after the
operator selects an endpoint. It can manage the separate lab listener but does
not change the system default output. If one endpoint's format cannot be read, it remains listed with an
unavailable-format indication.
Endpoints with the same display name have numbered labels in both the output list
and listener selector. Numbers are ordered by endpoint ID while the set of
same-name devices remains unchanged; adding or removing one may change the numbers.
Build the web assets and run the prototype from the repository root:

~~~powershell
Push-Location apps/desktop-ui
npm ci
npm run build
Pop-Location
cargo +1.98.1 run --manifest-path tools/tauri-output-prototype/Cargo.toml --locked
~~~

For the **Bluetooth system playback** experiment, pair a compatible source in
Windows, choose **Refresh Bluetooth sources**, select it, and choose **Connect
Bluetooth**. Use **Disconnect Bluetooth** to stop. A connection shown as open
does not confirm sound is audible; this system-routed path does not supply PCM
to the SoniMesh mixer. Playback and disconnect behavior still need real-device
validation. If connecting from the desktop fails, choose **Wait for phone to
connect** and initiate the Bluetooth connection from the paired phone. The panel
shows whether Windows is waiting or has opened the connection.

To check whether PCM reaches a Windows output endpoint, choose the endpoint in the
**Output endpoint** list and choose **Start PCM check** in the same panel. The default
endpoint is selected initially; choose **Refresh output devices** after changing
Windows audio devices, or enable **Follow Windows default output** to monitor the
current default and follow subsequent changes while the check runs. This setting is
remembered. If a switch fails, the check attempts to restore the previous endpoint;
refresh the output list to retry. If Windows reports no default or the list cannot
be read, the current check continues and the panel reports the problem. This does
not change the Windows output route. Play audio through the selected endpoint and
watch its name, sample count, and recent peak. Stop the check when finished. It
reports only aggregate activity;
the endpoint mix can include audio from other applications and does not identify
the Bluetooth source. No PCM is retained by the probe.
**Copy Bluetooth observation** copies the latest connection state and output
monitor counters for comparison between runs. It omits device names and IDs,
marks unavailable status checks, and describes the PCM as the Windows mix rather
than attributing it to Bluetooth. The snapshot alone does not establish audible
playback or a source-specific PCM path.
The Windows loopback capture lab accepts default endpoint rates from 8 to
192 kHz when the rate forms an integer 20 ms stereo block; it converts captured
audio to the lab's 48 kHz Opus format. This remains system-mix capture and does
not expose a source-specific Bluetooth PCM stream.
On 2026-11-26, hardware checks started and stopped loopback on the selected
default and one non-default endpoint. The run did not establish audio-signal
capture. Full Bluetooth and output-probe results are recorded in
[`docs/measurements/2026-11-26-windows-bluetooth-output-probe.md`](./measurements/2026-11-26-windows-bluetooth-output-probe.md).

The inbound-wait hardware check below requires exactly one listed playback
candidate, prepares Windows to accept a remote connection for two seconds, and
then closes it. It does not initiate a connection from the phone. On
2026-11-26, the check passed. A direct-open retry returned `UnknownFailure` and
HRESULT `0x8007001F`; its cause remains unknown.

~~~powershell
cargo +1.98.1 test --manifest-path tools/tauri-output-prototype/Cargo.toml real_windows_inbound_wait_reports_state_and_closes -- --ignored
~~~

This separate prototype uses Rust 1.98.1 for its locked Tauri dependencies; the
shared workspace remains on Rust 1.85.0. Windows WebView2 is required. To use
its **Paired audio lab**, first build the child listener from the repository root:

~~~powershell
cargo build -p opus-codec-prototype --bin paired-audio-lab --features playback
~~~

The listener process controller is shared in `tools/paired-lab-control`. Run its
unit tests separately with `cargo +1.88.0 test --locked --manifest-path
tools/paired-lab-control/Cargo.toml`; the output probe has its own test suite.
The controller's ignored tests start the real listener on fixed lab ports, so
run them one at a time after building the listener above.
`real_listener_starts_and_stops` needs TCP 47612 and UDP 39094 free:

~~~powershell
cargo +1.88.0 test --locked --offline --manifest-path tools/paired-lab-control/Cargo.toml real_listener_starts_and_stops -- --ignored
~~~

To verify conflict-free startup when fixed ports are occupied, set either lab
port to `0`; the listener reports its assigned port and includes the media port
in the generated invitation. `real_listener_reports_ephemeral_media_and_control_ports`
checks both reported ports and stop cleanup. It uses the Windows default output
and does not send media:

~~~powershell
cargo +1.88.0 test --locked --offline --manifest-path tools/paired-lab-control/Cargo.toml real_listener_reports_ephemeral_media_and_control_ports -- --ignored
~~~

On 2026-12-07, this test passed with both ports set to `0`; the listener
published a ready invitation with nonzero assigned ports and cleared the active
port fields on stop. This verifies the desktop lab process and snapshot path,
not Android connectivity or audible playback.
Also on 2026-12-07, an API 37 x86_64 emulator used a playback-enabled listener
bound with `--control-port 0 --media-port 0`. The invitation reported TCP 4232
and UDP 55965, and `PairedAudioInteropTest#pairs_starts_sends_opus_and_stops`
completed with 100 authenticated packets and 100 decoded frames (peak 0.250).
This verifies dynamic-port invitation and synthetic UDP delivery over the
emulator-to-host route. A separate `PairedCaptureTest#captures_after_pasted_invitation`
initially passed its Android UI/service assertions while the listener received no
media in two attempts. On 2026-12-07, the debug and test APKs were rebuilt and
reinstalled, then the same interactive test was repeated against a dynamic-port
listener (TCP 13974, UDP 49388). It passed with the new assertion that the local
sent-packet counter must advance; the listener accepted and decoded 154 frames
(peak 0.890) on the first run and 157 (peak 0.097) on the second, with no rejects,
late packets, or resynchronization drops. The earlier zero-packet result was not
reproduced; its cause is undetermined. This remains emulator-host loopback
evidence, not physical WLAN, human listening, or production pairing.
On 2026-12-07, the same listener path also passed
`PairedAudioInteropTest#resumes_after_media_pause`: the listener observed an
intentional 4,004 ms media gap, resumed receiving, decoded all 100 packets, and
reported six PLC decisions with no rejects, late packets, resynchronization drops,
or decode errors. This exercises software pause/recovery behavior only; it does
not establish physical-network recovery or audible continuity.
The continuous-listener case also passed on the same date: one listener accepted
two successive sessions, each with 100 authenticated and 100 decoded frames,
without rejects, late packets, or resynchronization drops. This confirms repeated
software session setup against one running lab process.
After adding the sent-packet assertion to the shared Android capture flow,
the complete instrumentation suite passed on the same AVD on 2026-12-07: the
authoritative XML report contains 98 tests, zero failures, zero errors, and 26
skipped cases. Gradle's terminal summary counts the skipped cases in its final
124-case total. Listener-backed and soak cases requiring external arguments were
not exercised by this unconfigured suite; the separate recovery run above covers
the listener-backed manual-retry path.

The probe first looks for `paired-audio-lab.exe` alongside its own executable.
In debug builds it falls back to `target/debug/paired-audio-lab.exe` in this
checkout. For a manually assembled release, place a playback-enabled listener
alongside the probe executable; this is not an installer or a production pairing
flow. Start the listener in the window and scan its lab invitation with the Android audio lab's
**Scan lab invitation** button. The built-in scanner requests camera permission;
copy and paste remains available if scanning cannot be used. The
experimental QR contains the same hexadecimal test payload as the text field;
it is not the production binary QR representation from ADR 0018. A scan from a
non-loopback address also fills the UDP destination by default; a loopback
invitation keeps the separately configured UDP destination for ADB reverse.
For a relay on a different host, enter its UDP address and turn off **Use
invitation address for UDP when scanning or starting** before scanning or
using **Apply invitation and start paired capture**. This choice survives
activity recreation and defaults to on when opening a new lab activity. It
controls only the address: an invitation containing a UDP port still applies
that port. The separate **Apply invitation payload** and **Apply invitation
and use address for UDP** actions keep their explicit address behavior.
For a direct connection, the probe wraps the lab invitation by default with the
running listener's UDP port as `SONIMESH-LAB1:<port>:<hex>`. Android
accepts this experimental text in scan, paste, and share flows and applies the
port along with the invitation and reports the applied port in the status. The
unwrapped hexadecimal invitation remains available by clearing the direct-port
checkbox. For a relay whose listen port differs from the receiver's, optionally
enter the relay listen port in the field that appears; the same experimental
wrapper then carries that port. Leave it blank to use the unwrapped invitation
and configure the Android port separately. An invalid port disables the QR,
copy, and share actions until corrected. For a relay on another host, also turn
off Android's scan-address option as described above.
When window session storage is available, the choice is retained when the panel
is reopened along with the relay port; the panel resets them when it observes
the listener stopping.
During capture, setup feedback is shown separately so it does not replace the
active capture status. The updated fields apply to a later capture.
The paired request also snapshots its invitation before requesting permissions
and screen-capture consent, so changing the next setup during that flow does not
replace the invitation used by the pending request.
This wrapper is a lab convenience, not the production pairing QR format.
The probe recognizes numbered listener session events and keeps connection
endpoints out of its event history. To exercise the listener-to-snapshot path,
install both audio-lab debug APKs on the API 37 emulator, map the control port
with `adb reverse tcp:47610 tcp:47610`, build the playback listener above, then
run:

~~~powershell
cargo +1.88.0 test --locked --offline --manifest-path tools/paired-lab-control/Cargo.toml emulator_capture_updates_real_listener_snapshot -- --ignored
~~~

The test defaults to `emulator-5556`; set `SONIMESH_LAB_ADB_SERIAL` to use
another emulator instance. It selects the first available non-default CPAL
output; set `SONIMESH_LAB_OUTPUT_ID` to select a specific non-default endpoint.
On 2026-11-25 this test observed an active decoded signal and retained decoded
frame counts after the Android test stopped. It covers the Windows listener,
snapshot parser and emulator loopback, not the window interaction, audible
playback or a physical WLAN.
On 2026-12-05 it sent `buffer 80` while an API 37 x86_64 emulator session was
decoding: the session stayed active and kept decoding, and the listener reported
80 ms during and after the session. That run does not compare playout before and
after the change or check audible output.
On 2026-12-07, this integration test passed again on
`Medium_Phone_API_37.0` using `emulator-5580`. It confirmed a live 80 ms buffer
change while decoded audio continued, then retained the setting and final media
observations after the capture ended. This remains emulator loopback evidence;
it does not establish an audible improvement or physical-network behavior.
The test now also requests a switch to a non-default output during the same
decoded session and requires an `applied` acknowledgement followed by more
decoded media. It starts playback muted at volume zero to avoid sending test
audio to a physical output. On the 2026-12-07 run this output-switch assertion
passed as part of the 18-second integration test; it verifies listener control
and snapshot continuity, not audible output quality.
The same test also passed on 2026-12-07 with `SONIMESH_LAB_OUTPUT_ID` set to a
specific non-default Windows endpoint. This exercises the explicit endpoint
selection path as well as automatic discovery; the listener still runs at
volume zero and the result remains software decode evidence only.

For a host-paced soak of the same path, use the same emulator setup and run:

~~~powershell
$env:SONIMESH_LAB_ADB_SERIAL = "emulator-5580"
$env:SONIMESH_LAB_SOAK_SECONDS = "600"
$env:SONIMESH_LAB_SOAK_REPORT = ".dev/paired-lab-soak-600s.md"
cargo +1.88.0 test --locked --offline --manifest-path tools/paired-lab-control/Cargo.toml emulator_soak_reports_playout_drift -- --ignored --nocapture
~~~

`SONIMESH_LAB_SOAK_SECONDS` sets the capture duration from 10 to 86400 seconds
(default 300). `SONIMESH_LAB_STARTUP_BUFFER_MS` (default 60) and
`SONIMESH_LAB_ADAPTIVE=1` select the listener's playout settings, and
`SONIMESH_LAB_SOAK_VOLUME` sets its starting receiver volume (default 0, so the
host stays silent while decoding continues). `SONIMESH_LAB_SOAK_REPORT` writes
the Markdown report to a file; the report is also printed. The harness uses TCP
47610 and UDP 39094 like the capture test above and needs both free.
[Testing and measurement](./testing-and-measurement.md) defines the procedure
and how to read the drift estimate.
On 2026-12-07, a 120-second fixed-playout run produced
`.dev/paired-lab-soak-120s.md`: 5,992 Android sends, 5,956 accepted packets,
5,941 decoded frames, no concealment/late/resynchronization events, and a
later repeated fixed run replaced that file with a per-status-line occupancy
table: 5,979 Android sends, 5,974 accepted packets, 5,970 decoded frames, no
concealment/late/resynchronization events, and an inconclusive +0.27 frames/min
trend. The earlier fixed result (+4.6 frames/min) and an otherwise similar
adaptive result (+1.6 frames/min, about +526 ppm, in
`.dev/paired-lab-soak-120s-adaptive.md`) was close to the prior adaptive run
(+1.5 frames/min, about +502 ppm). The earlier fixed result (+4.6 frames/min)
varies more than the repeated adaptive results and may reflect short-run host
conditions. These samples are useful for exercising the report and controller
path, but do not establish an adaptive benefit or qualify physical-device drift
or the documented 8-hour/24-hour gates.
The same fixed setup also completed a 480-second run in
`.dev/paired-lab-soak-480s.md`: 23,977 Android sends, 23,983 accepted packets,
23,971 decoded frames, three concealments, and two late packets. All five
disturbances occurred during the first roughly 55 seconds; the following 430
seconds had no new concealment, late, or resynchronization event, a 9–11 frame
buffer, and an inconclusive +0.04 frames/min trend. This is the longest current
software sample, still below the 8-hour/24-hour qualification gates.
The 10-second minimum harness check on 2026-12-07 reported 454 Android sends,
484 accepted packets, and 481 decoded frames with no PLC, late, or resync events.
It produced no drift estimate because the clean observation interval was shorter
than one minute; this validates the short loopback harness path only.
An independent 60-second fixed-playout rerun on 2026-12-07 wrote
`.dev/paired-lab-soak-60s-followup.md`: 2,971 Android packets sent, 2,980
accepted, 2,972 decoded, with zero concealment, late packets, or resynchronization
drops. The listener observed 62 seconds including startup and shutdown, and its
buffer remained between 7 and 8 frames after capture began. No drift estimate was
reported because the clean interval did not meet the 60-second estimator window;
this confirms repeatable short soak behavior, not a long-run drift qualification.
Also on 2026-12-07, a 60-second paired capture soak used an OS-assigned control
port 5171 and media port 64993 through the emulator-host route. Android reported
2,970 sent packets and a 96 kbps encoded-payload average; the listener accepted
3,007 packets and decoded 3,006 frames with peak 0.095, zero rejects, zero media
gaps, zero resynchronization drops, one late packet, and three PLC frames. The
Android value is sampled by instrumentation while the listener value is its
final post-drain count, so their observation windows differ. This is dynamic-port
loopback evidence and remains below the long-run and physical-device gates.

Also on 2026-12-07, `PairedCaptureTest#keeps_paired_capture_for_requested_soak_duration`
held the interactive Android capture active for 60 seconds on the API 37 AVD.
Instrumentation observed 2,967 sent packets and a 96 kbps encoded-payload
average; the listener accepted and decoded 3,010 packets with zero rejects,
media gaps, late packets, or resynchronization drops, and three PLC frames. The
sender and listener counters cover slightly different startup/drain windows.
This validates one-minute emulator capture liveness and stop cleanup, not physical
device behavior, power, acoustic quality, or long-run drift.

The main Tauri shell also exposes the existing paired lab listener in a separate
controlled-network panel. It can start and stop `paired-audio-lab`, copy its
invitation, and send listener-confirmed volume/mute commands for an active lab
session. During active playback it can request one of the currently listed
outputs or the system default; the panel follows the listener's pending and
confirmed switch status. Each explicit endpoint request refreshes the CPAL
inventory and rejects a device that has disappeared before forwarding the
command; the system-default request remains available independently. If a
switch is rejected, the panel keeps the listener's reason visible and refreshes
the endpoint list so a removed output can be replaced without restarting the
listener. Each listener start re-enumerates endpoints and uses the saved choice
when available, falling back to the current system default or first endpoint if
that choice disappeared; the saved preference remains available if the endpoint
returns. This process remains a test fixture; production
receiver, pairing, stream controls, and live diagnostics stay unavailable in the
shell. The panel remembers its host, ports, startup buffer, playout mode, and
initial volume in local browser storage so repeated experiments need less setup.
The panel applies the listener's unicast IPv4 rule before starting: unspecified,
multicast, and global-broadcast addresses are rejected immediately, while
loopback remains valid for the ADB-reversed emulator workflow.
The output-probe entry point applies the same rule to manual and window-open
auto-start requests, so an invalid saved address cannot launch a listener before
the operator sees the validation error.
Malformed or out-of-range saved values fall back to defaults; invitation data is
not part of these preferences. When a session has observations, the panel can
copy, share, or download a bounded plain-text evidence file named
`sonimesh-lab-session-evidence.txt`; the downloaded evidence excludes the lab
invitation and keeps the same warning that software observations do not confirm
audible playback.
On 2026-12-07, the ignored Windows `real_listener_starts_and_stops` integration
test passed with the playback-enabled listener and the host's default output. It
verified invitation and selected-port publication, a control-client disconnect,
listener-confirmed volume/mute/startup-buffer changes, stop cleanup, and a
subsequent start against an unavailable output failing cleanly. The test sent no
media packets, so it does not verify audible playback. The companion
`real_listener_reports_control_port_conflict_and_retries` test also passed,
confirming the listener reports an occupied control port and starts after that
port is released. These are host process and output-backend checks, not a
connected Android-to-Windows audio session.

**Scan and start paired capture** applies a valid scanned invitation and then
requests the usual recording permission and screen-capture consent. A cancelled
scan or invalid invitation does not start capture. **Scan lab invitation**
continues to apply the invitation without starting, so the operator can review
or edit the addresses first.
On 2026-11-26, an API 37 x86_64 emulator received a simulated scanner result
containing `SONIMESH-LAB1:39094:<invitation>`, used ADB-reversed control and
the emulator host alias for UDP, and completed capture and stop. The software
listener on UDP port 39094 accepted and decoded 157 packets with a 0.104 peak
and three PLC decisions. The `PairedCaptureTest#captures_after_scanned_invitation`
instrumentation required `-e expectedMediaPort 39094` because the invitation,
rather than the test's initial media-port field, sets the port. This did not
test camera recognition, physical WLAN, or audible output.
On 2026-12-07, `PairedCaptureTest#captures_after_scanned_invitation` passed on
the API 37 x86_64 `Medium_Phone_API_37.0` AVD against `paired-audio-lab` using
control port 47610 and invitation-selected UDP port 39093. The listener verified
pairing and decoded 155 frames from 156 accepted packets, with peak 0.096, three
PLC frames, one late packet, and no decode errors. The companion
`PairedCaptureTest#captures_when_next_invitation_changes_during_consent` also
passed: changing the next invitation while system consent was open did not
replace the pending session; the listener verified the original invitation and
decoded 155 frames from 155 accepted packets, with peak 0.335 and no late or
decode-error frames. Both are software loopback results and do not establish
camera QR recognition, physical WLAN, audible output, or latency.
For a pasted or shared invitation, **Apply invitation and start paired capture**
follows the same address option as scanning. By default, a non-loopback control
address also becomes the UDP destination, while a loopback invitation retains
the separate UDP address for ADB reverse. The address option is remembered when
the lab is reopened; **Clear saved lab setup** restores its default. Invalid input or an already active
capture does not start a session.
The manual SPKI path also has **Paste desktop SPKI**, which validates the copied
hex key before filling the pairing field.
On 2026-11-23, an API 37 emulator test exercised the pasted-invitation flow;
the local software listener verified pairing and decoded 151 frames without
decode errors. This does not validate physical WLAN or audible playback.
On 2026-11-23, an API 37 emulator test injected a valid scanner result and
completed consent, pairing, capture, and stop; the software listener decoded
154 frames. A separate test rejected invalid scan contents before capture.
These checks did not exercise camera-based QR recognition or physical WLAN.
The lab's optional test tone continues across activity configuration recreation;
the button still stops it, and finishing the activity releases it. An API 37
emulator test on 2026-11-23 checked the AudioTrack play state and stop control
across recreation; it did not check audible output or physical-device behavior.
In a separate paired capture, the same emulator recreated the activity while
capturing a test tone. The active signal status remained after recreation and
the software listener decoded 309 frames with a 0.095 peak and no decode errors.
This checks emulator loopback rather than continuous physical playback or WLAN.
The control address defaults to `127.0.0.1` for ADB reverse; for a controlled LAN use an address Android can
reach. The listener defaults to TCP 47610 on all IPv4 interfaces and UDP 39093.
The probe can select a different TCP control port before starting; its invitation
contains that port so Android connects to the selected listener. For an emulator,
configure the matching `adb reverse` mapping for the selected TCP port. Manual
SPKI setup also accepts the listener's TCP port; changing the port of an imported
invitation switches the next capture to the manual lab setup. The lab
plays through the selected output, or the default output when no device is
selected. Refreshing the device list retains an explicitly selected output when
the same endpoint remains available. If it disappears or its format is unavailable,
the listener cannot start with that selection. The probe remembers the endpoint ID
for the window session and restores it after a refresh when that same endpoint is
uniquely available again, including after reopening the view. Otherwise choose
another output or the system default; an unavailable selection does not silently
become the system default. The ID is not written into the saved lab settings.
During an active session, choose another output (or the system default) and use
**Apply output**. The probe waits for the listener's result; a failed query leaves
the current output running, and a failed start attempts to restore it. The output
selector is disabled while the request is pending. Reopening the probe refreshes
the output list automatically; use **Refresh devices** to retry a failed refresh
or update the list after changing devices. If the session
ends, start a new session before trying again. A 2026-11-26 Windows process test
confirmed default-output and unavailable-device responses during a paired session;
it did not establish a physical endpoint switch or audible continuity.
On 2026-11-25, an API 37 x86_64 emulator used a port 47612 invitation and ADB
reverse to pair, capture a test tone, send UDP audio, and stop; the software
listener verified the decoded signal. A separate manual-SPKI run on the same
port also completed after the next setup's port changed during consent; the
pending request retained its original port. The desktop probe separately started and
stopped a listener on that port. These checks do not establish physical WLAN or
audible playback.
Choosing the system default clears any previously saved explicit device selection.
The probe also honors a saved default when older settings retain a device description. On
2026-11-23, an explicitly selected endpoint remained selected after a refresh in
the Windows Tauri probe. This check did not cover device removal, reordered
devices, or audible playback.

Set the startup buffer before
starting the listener (0–120 ms in 20 ms steps, default 60 ms); it controls the
initial playout wait, not adaptive jitter or measured end-to-end latency.
Changing it while the listener runs sends the value to that listener, which
applies it at its next playout start, and keeps it for the next start. The
probe shows the listener-confirmed value under **Running listener settings**
and disables the control until a status line reports the value or five seconds
pass; without a confirmation, the control returns to the listener's reported
value. A restored view shows the running listener's value in the control.
The
optional **Adaptive (experimental)** playout mode uses the Balanced target
and a bounded gate after that initial wait. Gated ticks can produce silence and
target decreases do not accelerate playback; compare it with the default fixed
mode before drawing conclusions. Neither mode proves physical latency or audio
quality.
On 2026-11-23, an API 37 emulator paired with the software-only listener in
adaptive mode and completed a short synthetic-tone capture: 151 packets and
151 decoded frames, with no rejected packets or PLC frames. This checks the
software path only; it does not establish WLAN or audible-playback behavior.
Stopping the listener terminates the
experiment immediately, including any active session; closing the probe also
stops its child. During an active session the probe shows the listener's
initial and five-second cumulative packet and decode counters, decoded peak, buffered frames,
and output recovery state. These are software observations, not proof of audible
playback. Media arrival and output recovery transitions are emitted promptly;
the cumulative counters retain their five-second cadence. The last observations
remain while waiting and after stopping the listener, and clear on the next
listener start or client attempt. Stopping the listener terminates an active
session immediately, so its retained counters are only the last available update,
not a final post-drain report.
Media arrival transitions received before the first cumulative status are kept
for that session and included when its first counters arrive.
On 2026-11-24, the Windows probe's ignored real-listener test sent 513 volume
commands without UI status polling and observed the last acknowledgement through
the background drain. Reproduce it after building the playback-enabled listener,
with TCP 47610 and UDP 39094 free:

```powershell
cargo +1.98.1 test --manifest-path tools/tauri-output-prototype/Cargo.toml real_listener_output_is_drained_without_ui_polling --locked --offline -- --ignored
```

This exercises the child process and control-output pipe without an active audio
session; it is not evidence of playback or sustained-load audio continuity.
On 2026-12-05 the same test also sent `buffer 80` after the volume burst and
read the acknowledged 80 ms through the background drain.
During an active session, the probe also shows the last reported one-second
decoded-frame count and peak before output gain, excluding concealment. A zero
frame count means no frames were decoded in that interval, not decoded silence.
If no new signal line has been read for three seconds, the probe labels the
last observation as stale in both the window and copied or shared evidence. The
timer measures when the probe read the listener output, not when audio was
played; output buffering can delay observations.
This observation clears when the session ends and does not establish audible
playback. Rebuild the listener after updating the probe so it supports the
`--signal-status` option.
Once the listener reports decoded or concealed frames, **Session observations**
shows a **Concealed share**: concealed frames divided by decoded and concealed
frames, truncated to 0.1%. Copied and shared evidence repeat the line. It counts
frames the decoder produced without their packet and does not weigh loudness,
so it is not a listening-quality measure.
When observations are available, **Copy session evidence** copies a bounded text
summary of the displayed status, confirmed listener control/media ports, counters,
active-session signal interval, and latest listener lifecycle events without
including the invitation or audio data. The listener retains the
latest 32 transitions and bounds each stored event; copied events are shortened
again to keep the operator report compact. If clipboard access is unavailable,
the visible metrics and events remain available for manual selection.
If a listener ends before producing metrics, the same action remains available
when lifecycle events exist and copies status plus those events so an early
startup or session failure can still be attached to a local report.
The desktop shell lab panel also keeps the last reported counters and recent
listener events visible after stopping, with the same copy action. These values
may predate the listener's final output and are not described as a post-drain
report. The panel can also share that bounded evidence through the system share
API, falling back to copy when the API is missing or rejects the share; canceling
a share leaves its notice unchanged. While the listener is running, the panel
displays a QR code and Share invitation action only after it reports its selected
UDP port; sharing follows the same fallback behavior. The QR and payload use the same
`SONIMESH-LAB1:<media-port>:<invitation>` format accepted by the Android lab.
**Share session evidence** sends the same bounded summary through the browser
share API when the Tauri web view exposes it, and copies it to the clipboard when
the API is missing or rejects the request. A cancelled share leaves the current notice unchanged; neither path
includes the invitation or audio data. When no lifecycle events have arrived,
the evidence omits the empty event section.
For adaptive playout the observations also show the current target and range,
smoothed arrival jitter, gated ticks and forced playouts. These values describe
the current stream epoch: a decoder or jitter reset clears their history, while
the separate session counter tracks stream resets. A zero target means no adaptive
target has yet been published for that epoch. Session observations report the
actual playout mode independently of the next-start selection in the window.
In a second API 37 software-only capture on 2026-11-23, the final report showed
153 decoded frames, an adaptive target of 2 frames (range 2–4), 6 gated ticks,
and no forced playouts. This short emulator observation does not establish WLAN,
latency, or audio-quality behavior.
The probe's volume and mute controls apply to the lab receiver, including
successive sessions and output recovery while the listener remains running.
They do not change the system volume. The controls wait for the listener's
reported value before accepting another adjustment. While adjusting the volume
slider, the window shows the selected value separately from the confirmed value;
the selection is sent when the adjustment is committed. If confirmation does not
arrive within five seconds, the probe allows a retry and reports that the result
is unknown; the displayed value remains the last one received from the listener.
On 2026-11-23 the Windows host's real-listener test selected its default output,
started the playback-enabled child, recovered from a deliberately incomplete
connection, observed the listener report volume 35 and muted, and stopped it.
The test also checked rejection of an unavailable output identifier. This covers
the host-to-child control path, not the window interaction or audible playback.
The probe prevents its test tone and listener from playing at the same time,
including across a page reload. Finish the test tone before starting the
listener, and stop the listener before testing an output. This does not control
audio from other applications.
This development-only UI uses
the public test invitation and does not establish product pairing, audibility,
or latency evidence.
Its application icon uses the Feather `headphones` icon (MIT license).
On 2026-11-22, a Windows desktop debug build opened this window and displayed
five CPAL output endpoints, their formats, and the default marker through the
Tauri IPC path; a refresh retained the five listed endpoints. This is a
read-only enumeration check, not playback evidence.
On the same date, a test tone was requested through the window on a virtual
Windows output endpoint; the CPAL stream reported callbacks without errors and
the UI reported completion. Audibility was not assessed.

## Core checks

~~~powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-targets --all-features
cargo run -p sonimesh-network-simulator
python tools/check_workspace_boundaries.py
python tools/check_workspace_members.py
python tools/check_doc_links.py
python tools/check_doc_dates.py
python tools/check_fuzz_targets.py
python tools/check_adr_index.py
python tools/check_preview_alignment.py
python tools/check_pairing_vectors.py
python tools/check_pairing_qr_vectors.py
python tools/check_pairing_proof_frame.py
python tools/check_control_frame_vectors.py
python tools/check_media_header_vectors.py
python tools/check_media_key_vectors.py
python tools/check_negotiation_vectors.py
python tools/check_media_crypto_vectors.py
python tools/check_sequence_replay.py
python tools/check_media_limits.py
python tools/check_android_capture_boundary.py
python tools/check_output_soak_log.py --self-test
python tools/check_output_realtime_boundary.py
python tools/check_output_lifecycle_log.py --self-test
python tools/check_output_recovery_log.py --self-test
python tools/android_capture_preflight.py --self-test
python tools/android_discovery_preflight.py --self-test
python tools/check_android_capture_record.py --self-test
python tools/check_android_discovery_record.py --self-test
python tools/check_ci_wiring.py
Push-Location apps/android
.\gradlew.bat lintDebug testDebugUnitTest assembleDebug --no-daemon
.\gradlew.bat :pairing-protocol:lint :pairing-protocol:assemble --no-daemon
.\gradlew.bat :pairing-client:lint :pairing-client:testDebugUnitTest --no-daemon
.\gradlew.bat :discovery-spike:lintDebug :discovery-spike:assembleDebugAndroidTest --no-daemon
.\gradlew.bat :tls-provider-spike:assembleDebugAndroidTest --no-daemon
Pop-Location
Push-Location apps/desktop-ui
npm test
npm run build
Pop-Location
~~~

## Android device checks

With an Android device or emulator connected, run the pairing codec's published
vector and copy-ownership tests with
`./gradlew.bat :pairing-protocol:connectedDebugAndroidTest` from `apps/android`.
The library provides codecs only; the capture-only app does not use them at
runtime and this check does not exercise scanning or a pairing connection.

To exercise the Android pairing client with the desktop invitation listener on
an emulator, build and install the TLS spike APKs from `apps/android`:

~~~powershell
.\gradlew.bat :tls-provider-spike:assembleDebug :tls-provider-spike:assembleDebugAndroidTest --no-daemon
adb install -r tls-provider-spike/build/outputs/apk/debug/tls-provider-spike-debug.apk
adb install -r tls-provider-spike/build/outputs/apk/androidTest/debug/tls-provider-spike-debug-androidTest.apk
adb reverse tcp:47610 tcp:47610
~~~

Start `cargo run -p windows-tls-provider-prototype --bin pairing-lab` from the
repository root. In another terminal, set `$pin` to the printed public
`SPKI_HEX` and run one instrumentation method (restart the one-shot desktop
listener for each method):

~~~powershell
adb shell am instrument -w -r -e class 'com.sonimesh.tlsproviderspike.security.PairingClientInteropTest#pairs_with_desktop_invitation_listener' -e pairingSpkiHex $pin com.sonimesh.tlsproviderspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

The `rejects_a_changed_desktop_pin` method expects the desktop to exit with a
TLS error. The positive test also exchanges Hello messages and confirms the
20 ms capability on both sides. This lab uses a fixed public secret and ADB
loopback; it does not implement camera scanning, persistent trust, stream
lifecycle or physical WLAN validation. The QR expiry is interpreted by the
desktop invitation owner, whose monotonic clock is not comparable to the Android
device clock.

The vector pin checkers (`check_pairing_vectors.py`, `check_control_frame_vectors.py`,
`check_media_header_vectors.py`, `check_media_key_vectors.py`,
`check_negotiation_vectors.py`, `check_media_crypto_vectors.py`,
`check_sequence_replay.py`, and `check_media_limits.py`) reimplement
each documented version-one protocol boundary in pure standard-library Python and
cross-check the pins published in the protocol docs, the Rust tests, and the
Kotlin tests. The sequence/replay verifier reimplements the sender-side
`MediaSequence` exhaustion guard and the receiver-side 64-packet `ReplayWindow`
and cross-checks the Rust and Kotlin mirrors against the published boundary
semantics. `check_media_limits.py` re-reads the fixed media-plane and
control-frame numeric bounds (frame prefix, header, extended-header,
datagram, tag, plaintext, frame, start-stream, detail, and media-key epoch limits)
from the Rust sources, the Kotlin mirrors, and the `docs/mvp-baseline.md`
capacities table, and recomputes the derived bounds.
`check_ci_wiring.py` verifies
that every `tools/` checker is wired into CI with its required
mode, that the contributor-facing Core checks block documents the same tools with the
same modes, and that every Cargo command and Gradle task listed in that block also runs
in CI. `check_doc_links.py` verifies that every relative Markdown link in the
repository-owned documentation resolves to an existing file, skipping generated directories
and fenced code blocks. `check_doc_dates.py` verifies that every `> Updated:` date
declared by a design or measurement document is not older than the newest git commit that
changed the document's content, treating pure date-line refreshes as non-content so a date
edit does not immediately look stale. `check_workspace_members.py` keeps the Cargo
`[workspace] members` list in sync with the package manifests on disk so a new crate cannot
silently fall out of the workspace-wide test and lint gates.

## Fuzz checks

The shipping workspace does not depend on `libfuzzer-sys`; fuzz targets live in
the independent `fuzz/` workspace. From that directory:

~~~bash
rustup toolchain install nightly-2026-07-18 --component rust-src
cargo +nightly-2026-07-18 install cargo-fuzz --version 0.13.2 --locked
cargo +nightly-2026-07-18 fuzz check
cargo +nightly-2026-07-18 fuzz run control_frame -- -max_len=66052
cargo +nightly-2026-07-18 fuzz run adaptive_jitter_target -- -max_len=64
cargo +nightly-2026-07-18 fuzz run media_packet -- -max_len=1264
cargo +nightly-2026-07-18 fuzz run nominal_resampler -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run polyphase_resampler -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run channel_mapper -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run peak_limiter -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run drift_controller -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run drift_scenario -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_drift_scenario -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run fixed_slot_mixer -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_membership -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_jitter_scheduler -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_jitter_scheduler_4s -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_controller_membership -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run multi_stream -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run multi_stream_jitter_target -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run jitter_scheduler -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run jitter_target -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run target_gated_playout -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_membership_scenario -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run protected_media_ingress -- -max_len=1264
cargo +nightly-2026-07-18 fuzz run pairing_binding -- -max_len=4096
cargo +nightly-2026-07-18 fuzz run pairing_qr -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run pairing_proof -- -max_len=128
cargo +nightly-2026-07-18 fuzz run untrusted_control_stream -- -max_len=65540
cargo +nightly-2026-07-18 fuzz run negotiation -- -max_len=66052
cargo +nightly-2026-07-18 fuzz run stream_decode_worker -- -max_len=64
cargo +nightly-2026-07-18 fuzz run stream_format_adapter -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run native_opus_decode -- -max_len=1200
cargo +nightly-2026-07-18 fuzz run control_stream_coordinator -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run control_to_mixer -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run replay_window -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run pairing_invitation -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run reconnect_grace -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_output_controller -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run mixer_membership_controller -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run receiver_output_controller -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run pcm_render_source -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run receiver_pipeline -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run udp_receiver_pipeline -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run media_session_sender -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run export_retention_journal -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run media_session_allocator -- -max_len=64
~~~

Native Windows MSVC execution is supported and verified: install any current
nightly toolchain with `cargo-fuzz`, and put the MSVC ASan runtime DLL
(`clang_rt.asan_dynamic-x86_64.dll`, shipped under
`<VS>\VC\Tools\MSVC\<ver>\bin\Hostx64\x64`) on `PATH` before running a
sanitizer build, because the linked binary loads it at startup. Targets that
compile the bundled libopus through CMake additionally need the
`CMAKE_POLICY_VERSION_MINIMUM=3.5` environment variable described above. The
Linux CI job is configured for 512 executions per target; that finite run is a
smoke gate, not long-duration fuzzing or native Opus-decoder evidence.

On Windows, the read-only CPAL feasibility probe can enumerate output devices
without starting a stream:

~~~powershell
cargo run -p sonimesh-platform --example output_probe --features cpal-output
~~~

The following explicit lab command starts the default device for two seconds and
renders silence while recording callback sizes. It is not part of ordinary CI:

~~~powershell
cargo run -p sonimesh-platform --example output_smoke --features cpal-output
~~~

Set SONIMESH_OUTPUT_SMOKE_DEVICE_ID to an opaque endpoint identifier to target a
pinned output device instead of the current default; an empty or non-Unicode
value is rejected, and an unknown identifier fails closed. Both the CPAL smoke
and the direct-WASAPI prototype smoke accept the same identifier, with or
without the `wasapi:` prefix. This keeps the same bounded callback measurement
available for non-default endpoints such as a specific Realtek or USB device.

The long-running CPAL soak (`output_soak`) and the direct-WASAPI soak
(`wasapi_output_soak`) accept the same opaque endpoint identifier through
SONIMESH_OUTPUT_SOAK_DEVICE_ID, with the same empty/non-Unicode rejection and
fail-closed unknown-device behavior, so an eight-hour soak can target a pinned
endpoint instead of the current default on either backend.

The repeated lifecycle smokes (`output_lifecycle_smoke` and
`wasapi_lifecycle_smoke`) accept the same opaque endpoint identifier through
SONIMESH_OUTPUT_LIFECYCLE_DEVICE_ID, with the same empty/non-Unicode rejection
and fail-closed unknown-device behavior, so start/stop cycle evidence can also
target a pinned endpoint on either backend.

The `tools/latency-measurement` crate provides the deterministic MLS reference
signal and correlation offset estimator used by the acoustic timing workflow.
It has no dependencies and is covered by the ordinary `cargo test --workspace`
gate; run `cargo run -p sonimesh-latency-measurement -- --help` for the
`generate`, `measure`, `info`, and `summary` commands. It is a software
measurement aid, not a physical latency proof.

The `tools/opus-codec-prototype` workspace member compiles the candidate
`opus` binding and exercises it through the `sonimesh-audio`
`StreamDecodeWorker::new_for_opus` boundary: it encodes one deterministic
stereo frame for each negotiated 10 ms and 20 ms shape, decodes each, and
synthesizes one PLC block per shape, then rejects a malformed payload as a
bounded stream-local error, checks decoded and concealed RMS sanity, and sweeps
1,000 deterministic malformed payloads that must stay bounded. Run it with:

~~~powershell
cargo run -p opus-codec-prototype
~~~

Its Windows native build needs CMake on PATH and, on CMake releases that
removed pre-3.5 compatibility, the `CMAKE_POLICY_VERSION_MINIMUM=3.5`
environment variable; the Windows CI step sets that variable. This run is
native-build and basic decode/PLC evidence for ADR 0009 only; it is not a
quality, power, latency, Android ABI, or malformed-payload fuzz result.

To exercise the paired scheduler with the Windows default output and a short
generated test signal, run:

~~~powershell
cargo +1.85.0 test --locked -p opus-codec-prototype --features playback --test scheduled_opus paired_tls_scheduler_reaches_windows_output_callback -- --ignored --nocapture
~~~

On 2026-11-26, Windows 11 build 26200 passed this local loopback test with a
48 kHz, eight-channel Float32 default endpoint. One callback of 1,056 frames
contained non-silent decoded samples; the output stopped after StopStream. The
test uses a synthetic 20 ms stereo Opus source and an in-process TLS peer, not
an Android device or a physical network. It does not measure audible output,
latency, sustained playback, or device recovery.

For a local end-to-end media-path exercise, the `local-audio` binary in the
same prototype sends a generated tone through native Opus, encrypted UDP
loopback, the receiver and its render source. `--check` runs without audio
hardware. On Windows, `--play` opens the default output device:

~~~powershell
cargo run -p opus-codec-prototype --bin local-audio -- --check
cargo run -p opus-codec-prototype --features playback --bin local-audio -- --play [--endpoint ID]
cargo run -p opus-codec-prototype --bin local-audio -- --list-endpoints
cargo run -p opus-codec-prototype --bin local-audio -- --capture-check --seconds 5
~~~

This is a single-process lab with a public fixed test key and loopback sockets;
it is not phone capture, pairing, physical WLAN or a production session.
On Windows, `--list-endpoints` prints playback endpoint IDs, names, default status
and formats. `--play --endpoint ID` sends the quiet test tone to that endpoint.
Run it in one terminal alongside `--capture-check --endpoint ID` in another to
check the same endpoint. `--capture-check` reads the default endpoint or selected
one for at most 30 seconds, then passes
captured PCM through the same Opus, UDP, decode and software-render check. Start
non-silent playback on that endpoint first. The endpoint must currently report
8-192 kHz and form an integer 20 ms stereo block; other rates are rejected.
Rates other than 48 kHz are converted to the lab's 48 kHz Opus rate. Mono input
is duplicated and inputs with more than two channels use their first two
channels. This is a local feasibility check, not a Bluetooth-specific
PCM source or an audible output test. Software tests cover 8, 16, 24, 32, 44.1,
48, 88.2, 96, 176.4 and 192 kHz block sizing and resampling. High-rate endpoints
have not been validated with hardware. On 2026-11-26, the ToDesk virtual endpoint returned
captured blocks but only a 0.0001 peak during its test tone, so signal capture
on that endpoint remains unverified. On 2026-11-26, the default Windows endpoint
captured the prototype's own two-second test tone (226,560 samples, source peak
0.0812); 118 Opus frames were sent and decoded, including when both commands
selected its listed endpoint ID. A two-second run without active playback
correctly reported no captured samples. The listed Realtek non-default endpoint
also passed two repeated runs; each recorded one CPAL xrun and still decoded 149
frames. The xrun is a data discontinuity notification, so the capture check counts
it and continues. No endpoint identified as Bluetooth appeared in that
enumeration.

CI runs formatting, linting, and tests on Linux and Windows, and builds the
capture-only Android bootstrap with Java 21, API 36, and Build Tools 35.0.0.
The Android job proves a reproducible host build only; none of these checks
validate Android capture, Windows callback timing, acoustic latency, Opus
behavior, or physical WLANs.

## Dependency direction

~~~text
sonimesh-app            -> audio, network, platform contracts, protocol, diagnostics
sonimesh-network        -> protocol primitives
sonimesh-audio          -> diagnostics per-slot counters; crossbeam-queue behind its realtime queue boundary
sonimesh-platform       -> platform contracts; optional Windows CPAL feasibility adapter
sonimesh-diagnostics    -> standard library only
sonimesh-protocol       -> Prost-generated bounded control schemas
desktop UI              -> Vue/Vite control preview plus injectable low-rate Tauri adapter
Android                 -> capture-only phase 0A prototype; sender transport remains gated
~~~

Shared crates must not depend on Tauri, Vue, Compose, Android APIs, or a web
view. The desktop preview uses only low-rate state snapshots through
`apps/desktop-ui/src/bridge.ts`; it does not carry audio, keys, or realtime
callbacks. Platform implementations depend inward on these contracts.

`tools/check_workspace_boundaries.py` is the CI guard for the current direct
Rust graph. It uses Cargo metadata to enforce the six crate edges above and
rejects direct Tauri/webview, Vue, Android, JNI, and NDK dependencies in that
foundation. It also enforces the documented standard-library-only contracts by
rejecting any direct, dev, or build dependency in `sonimesh-diagnostics` and
`tools/latency-measurement`. It intentionally cannot prove source-level
execution-domain rules; those remain code-review and test requirements.

`tools/check_android_capture_boundary.py` guards only the phase 0A production
Android source set. It rejects direct networking, TLS/crypto/Keystore, Opus,
and NDK markers in `apps/android/app/src/main`, plus matching production
dependencies and `INTERNET` in the main manifest. The ADR 0008 loopback TLS
and Keystore experiments live in the separate `:tls-provider-spike` test app.
The guard does not qualify Android capture, native codec behavior, or indirect
dependency reachability.

## Cross-platform TLS lab probe

The `interop-server` binary and `DesktopInteropTlsTest` are an opt-in lab
experiment for ADR 0021. The server listens on `127.0.0.1:47610` by default,
generates a fresh certificate, prints its public SPKI and waits at most 30
seconds for one connection. Start it only when the test is ready:

~~~powershell
cargo run -p windows-tls-provider-prototype --bin interop-server
~~~

For an attached emulator, use `adb reverse tcp:47610 tcp:47610`, then run the
instrumentation test by its fully qualified class name, supplying `desktopHost`
as `127.0.0.1`, `desktopPort` as `47610`, and `spkiHex` as the server's printed
SPKI. A direct emulator invocation is:

~~~powershell
adb reverse tcp:47610 tcp:47610
adb shell am instrument -w `
  -e desktopHost 127.0.0.1 `
  -e desktopPort 47610 `
  -e spkiHex <SPKI_HEX_FROM_SERVER> `
  com.sonimesh.tlsproviderspike.test/androidx.test.runner.AndroidJUnitRunner
~~~

For a physical device the server requires an explicit reachable bind address
and the client needs the corresponding host and port. Both the Android test and
server must succeed. The fixed public lab secret provides no real peer
authentication; never reuse this probe's inputs in a product session. Ordinary
instrumentation runs skip the interop test when no arguments are supplied.
An emulator/ADB run is not WLAN or physical-device evidence and does not close
ADR 0021's cross-platform gate.

## Desktop UI checks

~~~powershell
Set-Location apps/desktop-ui
npm install
npm test
npm run build
npm run dev
~~~

Use `npm ci` instead of `npm install` when reproducing the CI dependency graph.
CI runs `npm ci`, `npm test`, and `npm run build` on current Ubuntu and
Windows runners with Node.js 22.22.2. `npm test` and `npm run build` are the
enforced gates repeated in the Core checks pre-CI contract; `npm install` and
`npm run dev` are local-dev conveniences only. This validates the deterministic
preview UI tests and production bundle only; it does not validate a live Tauri
shell, receiver owner, audio, pairing, or platform capability.

The bundled preview bridge remains the default browser implementation. The
injectable `TauriDesktopBridge` only maps low-rate commands to a shell-provided
`invoke` function; it does not create a receiver owner or carry audio, keys, or
realtime callbacks. The Windows Tauri shell exposes a one-shot **Test output**
command backed by the selected CPAL endpoint; this verifies that the callback
rendered the bounded tone without proving that speakers are audible to a person.
The shell saves an explicitly selected output ID in its Tauri app configuration
directory and restores it at launch when it is still present. Missing or invalid
settings use the default endpoint; a missing selected endpoint falls back to the
current default or first available endpoint. This preference does not change
the Windows system default. **Follow system default** removes the saved explicit
selection; returning focus to the window or refreshing the device list picks up
a later system-default change.
If device enumeration fails, the last list remains visible with a warning until
an output refresh or selection successfully enumerates devices again. A cached
state poll alone does not clear that warning.
The saved preference remains intact during that fallback. After reconnecting the
preferred endpoint, use **Refresh output devices** to select it again.
To keep the currently shown default or fallback device as an explicit preference,
choose **Keep this output**; the saved choice then remains fixed across refreshes.
The output inventory is cached between low-rate session snapshots. Use the
output panel's **Refresh output devices** control to re-enumerate endpoints after
connecting or removing a device. When multiple endpoints have the same name,
the panel numbers them in device-ID order in both the list and selected-device
card. The numbers distinguish the current list; adding or removing a same-named
endpoint may change them, while the saved selection continues to use its ID.
If the initial device enumeration fails, the shell retains that failure until an
explicit retry instead of presenting an empty list as a successful enumeration.
The loading screen provides **Retry output devices** for this situation.
Low-rate snapshot polling has a separate UI state from user commands, so a slow
device inventory refresh does not disable output selection. An in-flight snapshot
is ignored after a newer user command starts, preventing stale state from replacing
the command result.
The shell-neutral `DesktopControlOwner` now provides the
low-rate command owner for lifecycle, output, stream, and diagnostics actions;
the live shell currently binds only output inventory, selection, and test tone.
Control transports can use `execute_control_action` to route negotiated and
tokenized stream actions without duplicating start/rotate/stop dispatch logic.
`DesktopReceiverOwner` is the next composition boundary: it stores that owner,
the injected receiver pipeline, and optional stream counters together, while
leaving decoder, socket, and output construction to the application layer. Its
UDP specialization exposes one nonblocking packet poll and one decode/PLC step
per scheduler tick so the future shell can drive media work outside the output
callback. `DesktopReceiverOwner::tick_media` now combines those two operations
and returns both the packet admission and decode/PLC decision, so a scheduler
does not need to reconstruct the `arrivals_pending` input itself.
After pairing, `DesktopControlSession` is the shell-neutral transport adapter:
construct it with `DesktopControlSession::from_trusted_channel` and the
installed owner session token, call `poll_once` from the control loop, and call
`flush` when a nonblocking write reports `Pending`. It executes one bounded
envelope per tick, returns a correlated Hello with the selected version and
common capabilities, returns lifecycle statuses for start/rotate/stop, and returns a
correlated wire error for an owner rejection. Completed duplicate start/stop
requests receive status replies; pending duplicates and starts with unavailable
or not-yet-readmitted output receive retryable errors. After recreating output,
`DesktopReceiverOwner::recover_stream` reconnects a persisted stream to its
owned pipeline. This remains a composition boundary separate from the current
output-setup shell; it is not a proof of Windows receiver audio output.
`DesktopReceiverScheduler` now owns that receiver owner plus an optional control
channel, automatically retires a closed/error channel, and exposes the UDP
`tick_media` operation through the same scheduling boundary.
Before each control poll it flushes any reply left by a previous nonblocking
write; a full socket therefore pauses command intake for one tick instead of
turning a recoverable `Pending` write into a dropped session. The scheduler
retains its framing buffers across polls, so fragmented incoming frames and
partially written replies resume where the previous poll stopped. Explicitly
detaching a channel discards any unfinished frame or reply.
The UDP specialization also exposes `tick`, which runs one control poll and one
media poll/decode together, then pumps decoded PCM into the mixer until each
output queue is full or its source underflows. Inspect `pump()` alongside the
independent control and media results; a control or UDP error does not suppress
the pump. Each call performs a decode/PLC decision, so its caller must provide
the appropriate playout cadence. This is not a clock-driven runtime or a burst
drainer; callers needing faster packet polling must schedule that separately.
When a control poll returns `Closed` or an unrecoverable transport error, the
caller should invoke `mark_control_lost(now_ms, grace_duration_ms)` once. That
retires pending control work, moves the lifecycle to `Reconnecting`, and arms
the bounded reconnect window while leaving the UDP receiver available for the
same scheduler loop.
The UDP specialization also exposes `tick_at(now_ms)`, which observes reconnect
grace before running that same control/media work and returns the lifecycle,
control, media, and output-health results independently. A grace expiry therefore
retires the output before the tick continues, while a clock error or output
observation failure still does not suppress the media poll.
After a fresh trusted channel is accepted, call `attach_reconnected_control`
(`attach_trusted_reconnected_control` for the TLS wrapper). It clears the grace
window, returns the lifecycle to `Ready`, issues a fresh control token, and gives
the scheduler ownership of the new channel.
The composable polls the same low-rate snapshot command once per second and clears
that timer on unmount, so reconnect countdowns and asynchronous output faults do
not depend on a user clicking Refresh.

## File and module size

Keep one responsibility per module. When a source file approaches roughly 300
lines, first look for an existing domain boundary rather than growing a general
utility module. Tests may remain beside compact implementation code; larger
scenario suites belong in a crate's `tests/` directory.

## Realtime review checklist

Anything reachable from `RenderSource::render` must be demonstrated to avoid:

- allocation and deallocation;
- mutexes, waits, async work, or blocking I/O;
- decoding, network access, device discovery, logs, and UI IPC;
- uninitialized output on an underflow;
- queues without a fixed capacity and observable overflow policy.
