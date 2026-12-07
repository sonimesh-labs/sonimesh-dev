# Testing and Measurement

SoniMesh should promote a platform capability only after a repeatable test
produces evidence. This document separates deterministic tests from hardware-in-
the-loop validation.

For controlled paired-lab experiments, a local UDP impairment relay may forward
protected media through the bounded virtual-network model. The listener can bind
its media socket on an alternate port, and the Android lab can select its UDP
destination port independently. The relay does not touch the control connection or decrypt
media. Its seeded decisions depend on the packets actually received and their
arrival times; host scheduling and socket loss make a live run non-deterministic.
Record the relay profile and counters with each experiment, and do not treat its
results as physical WLAN, audible quality, or end-to-end latency evidence.
The relay also exposes the model's packet-counted loss bursts to exercise
playout interruption and recovery; host socket loss can change which packets
are counted by the model.
The live relay can also limit modeled UDP payload bytes per second and the number
of scheduled copies. Its counters distinguish queue-capacity drops from configured
loss; these model limits do not reproduce all physical link or socket behavior.
Optional periodic cumulative relay reports provide progress during a live run.
They count only packets observed by the relay, not network delivery or playback.
Writing reports can itself perturb live relay scheduling, so record when they are
enabled and do not treat their timing as a network measurement.
The relay accepts a fixed run duration of up to 24 hours, sufficient to support
the planned eight-hour software soak. This capability is not a completed soak
result; queued packets are discarded when the run ends.

`local-audio --check-via-relay` is a strict per-packet loopback check: it waits
for each packet before sending the next and therefore does not create a
continuous stream. The separate `--stream-via-relay` mode sends 100 Opus frames
at 20 ms intervals while polling independently and making playout decisions at
20 ms intervals after a 60 ms startup buffer. Record decoded, concealed, and
empty playout ticks with the relay's queue and loss counters. This live socket
exercise is useful for software-path behavior under a shaped relay, but host
scheduling means it is not a deterministic timing test or physical-network
evidence.

The scheduled receiver's optional startup wait has a software integration test
using native Opus, protected UDP, a virtual clock, and an in-memory output. It
checks initial buffering, loss concealment, and buffering again after a long
interruption or an invalid Opus frame. This does not measure hardware latency or
audible quality. The invalid-frame case checks that queued output is retired;
a separate mixer test verifies that retiring one stream leaves another intact.

## Latency measurement

### Software timing

Record monotonic timestamps for:

- capture read completion;
- frame aggregation;
- encode completion;
- send enqueue;
- receive;
- authentication completion;
- jitter-buffer playout decision;
- decode completion;
- ASRC output;
- output-ring enqueue;
- output callback consumption.

These timestamps explain the pipeline but do not, by themselves, prove acoustic
end-to-end latency because Android and Windows clocks are independent.

### Hardware or acoustic timing

Use a deterministic pulse or MLS signal that is capturable by the Android source
and record both the source reference and desktop output through a common audio
interface or calibrated acoustic setup. Compute the correlation offset and report
p50, p95, and p99 over multiple runs.

The `tools/latency-measurement` crate implements this workflow: it generates a
deterministic MLS reference WAVE file, reads WAVE recordings and reports each
recording's declared properties (sample rate, channel count, bit depth, format
tag, and length) for pre-measurement validation, estimates the correlation
offset, and prints per-run offsets plus a p50/p95/p99 summary. It is a software
measurement aid; the acoustic setup and the report metadata above still define
what the result means.

The Android paired-audio lab offers a one-shot 48 kHz, three-second MLS test
signal (seed 7) matching the generator's default sequence at reduced amplitude.
It is an operator-controlled source for a shared-interface experiment, not a
latency measurement. Generate the matching reference with
`generate --sample-rate 48000 --seconds 3 --seed 7`, record the source and output on a common timeline,
and document routing and clock setup. Android and desktop audio processing can
alter the signal; an unsuccessful correlation does not by itself identify why.
On 2026-11-25, a native libopus software test encoded the reference at 64, 96,
and 128 kbps and recovered a known inserted delay plus codec lookahead within
one sample using the measurement tool. It does not exercise Android MediaCodec,
network transport, hardware clocks, or audible playback.
An opt-in codec interoperability check can also encode the synthetic probe with
Android MediaCodec and correlate its desktop-decoded output. This isolated check
passed on an API 37 x86_64 emulator on 2026-11-25; it does not exercise capture,
networking, or physical audio devices. See [Development](development.md) for
the procedure.
The paired lab also offers an explicit, bounded in-memory check for the probe in
decoded receiver audio. It reports detection rather than physical latency; loss,
capture policy, or processing can prevent detection. The operator should run it
only with an intended test source, since the checked samples may contain other
capturable audio.
If the leading probe segment is unavailable, this check tries later segments of
the same known sequence; it does not infer the start time or repair missing audio.

Multichannel inputs are averaged by default. When the source reference or
microphone signal is on a known channel, select its one-based channel number
with `measure --reference-channel` or `--recording-channel`; the recording
selection applies to every recording. A common-interface recording can be used
as both inputs with separate channel selections. Record the chosen channels in
the measurement report. These are operator choices, not automatic signal
selection or evidence of physical latency by themselves.

For inputs on a shared recording timeline, `measure --aligned-start-ms` skips
the same interval in both channels before correlation, so a recording can start
before its probe. The search window then begins at that shared position. Record
the chosen start and ensure the reference probe is present in the selected
window; this option assumes the inputs are already time-aligned.

Every report must include Android model and build, Windows version, Wi-Fi AP,
network band, output device, sample rate, channel count, buffer mode, frame size,
Opus bitrate, jitter mode, and limiter configuration.

The UI should expose a playout-delay estimate and its components. A physical
measurement report should be the source of truth for the product's end-to-end
latency claim.

## Deterministic unit and property tests

Cover at least:

- packet header encoding, decoding, byte order, and size limits;
- published Rust/Kotlin vectors for media key derivation, nonce construction, and
  AEAD packet authentication;
- published Rust/Kotlin vectors for the fixed TLS 1.3 exporter inputs,
  role-separated pairing proofs, and one-time media-root derivation; a vector
  result does not qualify TLS-provider exporter support or QR SPKI pinning;
- the published pairing QR payload vector (bounded version-one encode/decode
  layout pinned by Rust, Kotlin, and Python mirrors; a scanned payload
  confers no trust by itself);
- pairing expiry, single use, bounded source/attempt admission, and proof-verifier
  gating before a session can become trusted;
- sequence exhaustion at the epoch boundary (pinned by the host-JVM
  `MediaSequence` mirror), duplicate detection, and replay windows (pinned
  by the host-JVM `ReplayWindow` mirror; both are independently cross-checked
  by the `check_sequence_replay.py` verifier);
- nonce uniqueness across streams, directions, epochs, and reconnects;
- UDP source-endpoint pinning: bind only after a protected packet succeeds,
  reject a changed endpoint before any processing, keep automatic same-session
  address migration disabled across key epochs, and reset the pin only for a
  fresh media session;
- Protobuf size limits, unknown fields, capability negotiation, typed status/error
  semantics, preserved media receiver, control-plane, and output/render
  error-source chains,
  bounded TCP framing
  under partial closure and permanent I/O failure,
  process-unique control-transport and asynchronous-operation tokens
  across coordinators and reconnects, pre-hello start/stop rejection,
  exact-payload duplicate command handling,
  and published Rust/Kotlin control-frame vectors including the exact media key
  epoch;
- jitter ordering, late packets, overflow, resynchronization, and bounded memory;
- PLC/FEC scheduling and frame-duration transitions;
- drift-controller convergence, limits, anti-windup, and reset;
- sustained clock-skew closed loops through the real receiver pipeline,
  polyphase format adapter, and mixer session: a nominal clock stays at the
  drift target without correction or resynchronization, within-cap fast and
  slow sources publish corrections with the correct sign while occupancy
  stays bounded and rendering continues, and a skew beyond the adjustment cap
  degrades to bounded hard resynchronizations without escaping the bounded
  PCM queue; and that in a two-stream mixer session one stream's sustained
  hard resynchronizations leave the other stream's occupancy, correction, and
  rendering undisturbed;
- per-stream gain and mute survival across output-device recreation: two
  admitted streams with distinct gain and mute settings render the expected
  mixed steady-state levels after the mixer session recovers the output, and a
  gain published to the recovered handle scales only its own stream;
- channel mapping, gain ramps, fades, clipping protection, and limiter behavior
  (exact-ceiling peak limiter with sample-instant attack, smooth release, and
  linked interleaved frames);
- nominal sample-rate conversion: equal-rate passthrough, upsampling/downsampling
  positions, drift bounds, the windowed-sinc start-up transient, and permanent
  SNR/passband regressions (997 Hz SNR above 100 dB for 48↔44.1 kHz conversion,
  passband gain within 0.1 dB, and out-of-band tone attenuation below −20 dB);
- capacity-clamped PCM queue occupancy, bounded callback refill exhaustion,
  coherent level/high-water snapshots, and saturating cumulative diagnostics
  counters under concurrent publication;
- all lifecycle-state transitions, including invalid transitions;
- output-device fallback and stream-recreation behavior.

Property and fuzz tests must guarantee that arbitrary bytes cannot panic, allocate
unbounded memory, or reach the decoder before authentication and length checks.
Authenticated malformed Opus payloads must also be tested because a paired peer
may be compromised.

The Rust foundation keeps deterministic adversarial-input regressions for bounded
control/media parsing and invalid AEAD payloads. The independent `fuzz/`
workspace adds LibFuzzer targets across the control, media, and bounded
audio-DSP boundaries (the full inventory lives in `fuzz/README.md`): arbitrary
control frames, mutations of all five published control payload shapes and the
hello negotiation, near-valid media packets, protected ingress, the pure
pairing-binding verifier, and bounded length-prefixed control framing fed
through arbitrary chunk boundaries. The ingress target
also constructs valid AEAD packets carrying arbitrary bounded payload bytes,
retries them as replay, uses undersized output storage, deterministically mutates a
flags byte in the authenticated header and a tag byte on every input plus a ciphertext byte for nonempty
payloads, and requires every rejected path to clear plaintext.
The pairing target exercises both local roles, rejects reflected and altered
proofs, and checks arbitrary proof input against the exact opposite-role proof.
The pairing QR target feeds arbitrary bytes and deterministic mutations of the
published vector through the bounded QR payload decoder, proving every
accepted view respects the documented field bounds and re-encodes byte-exactly.
The realtime audio targets feed adversarial rate metadata, sample payloads,
occupancy snapshots, arrival ticks, and membership scripts into the bounded
windowed-sinc nominal resampler, peak limiter, channel mapper, drift
controller, fixed-slot
mixer, arrival-jitter estimator, adaptive target controller, and per-stream
decode worker, and the realtime PCM render source, asserting the fixed
capacity, consumed/produced, gain, and initialized-output guarantees hold
on every accepted or rejected step.
The render-source target additionally compares every rendered output slice
and the published underflow, discontinuity, and refill-limit counters
against an independent queue-plus-render model under arbitrary queue
pushes, epoch retirements, render lengths, gain, and mute scripts.
Separate lifecycle targets drive arbitrary start, monitor, recover, stop,
health, and fail-start scripts through the single-stream receiver output
controller and the Phase 2 mixer output controller, asserting after every
step that the platform call counts, producer replacements, membership-handle
and published-format presence, published output-format diagnostics, and
redacted snapshot match an independent state model, that a fault is reported
at most once and retires the stream, and that recovery reuses the last
successful selection.

A separate target drives the control-domain mixer membership boundary
(`mixer_membership_controller`): arbitrary fast-path and adapted
admissions, removals, finite producer pushes, bounded gain and mute
changes, renders, and drains against the callback fixed-slot mixer,
asserting after every drain that the controller projection matches the
real slot table exactly, that pending commands drain to zero, and that
fail-closed admission (format mismatch, table full, command queue full)
leaves both sides unchanged.

A network-domain sender target drives the bounded media session
sender boundary (`media_session_sender`): byte-selected sends, oversized
frames, valid and fail-closed key-epoch rotation, fresh-session
installation, and routing migration over real loopback sockets, asserting
after every step that every accepted seal consumed exactly the next
per-epoch sequence and reached the current peer's protected ingress with
the expected header and plaintext, that an oversized frame is rejected
before touching the socket without consuming a sequence, and that failed
rotation leaves the context and sequence unchanged.

The bounded diagnostic export journal (ADR 0011) has a dedicated target that
drives arbitrary record sizes and input-selected count and byte bounds,
comparing the result, retained count, retained bytes, and next sequence
against an independent spec model and proving oversized bundles are rejected
before any record and eviction keeps the newest exports within both fixed
bounds.

`tools/check_fuzz_targets.py` keeps the manifest registration, fuzz README
inventory and runnable commands, and finite CI smoke list synchronized. Linux
CI is configured to compile these targets with AddressSanitizer and perform 512
executions per target as a finite smoke gate. A successful job shows
that the harnesses remain buildable under the pinned toolchain and catches
immediate regressions; it is not a sustained fuzz campaign, coverage acceptance
result, physical-network test, or malformed-input qualification of a future
native Opus decoder.

Independent cross-language vector verifiers in `tools/` recompute the published
Rust vectors from the documented labels, constants, and byte layouts using only
the Python standard library: `check_pairing_vectors.py` (HMAC/HKDF-SHA256
pairing proofs and media root), `check_pairing_qr_vectors.py` (the bounded
version-one pairing QR payload encode/decode layout and its published vector),
`check_media_key_vectors.py` (media key
derivation and the 96-bit nonce layout for both directions),
`check_negotiation_vectors.py` (bounded version-one hello capability
negotiation), `check_control_frame_vectors.py` (Protobuf wire encoding of all
five control payloads),
`check_media_header_vectors.py` (the fixed 36-byte media header), and
`check_media_crypto_vectors.py` (RFC 8439 ChaCha20-Poly1305 AEAD packet
sealing for the three published vectors: derived media key, nonce,
authenticated header, ciphertext, and tag). `check_sequence_replay.py`
reimplements the sender-side `MediaSequence` exhaustion guard and the
receiver-side authenticated `ReplayWindow` bitmap, then re-reads the Rust
pins (`src/replay.rs`, `src/media_key.rs`, and the sealer-level exhaustion
test in `src/media_crypto.rs`) and the Kotlin mirrors (`ReplayWindow.kt`,
`MediaSequence.kt`) plus their vector tests. `check_media_limits.py`
re-reads the fixed media-plane and control-frame numeric bounds (4-byte frame
prefix, fixed header, extended-header ceiling, complete datagram, encrypted payload,
Poly1305 tag, plaintext, 64 KiB control frame, start-stream
sample-rate/channel window, 512-byte detail, and media-key epoch) from
`src/media_header.rs`,
`src/media_crypto.rs`, `src/control.rs`, the Kotlin mirrors (`MediaHeader.kt`,
`MediaCrypto.kt`, `ControlFrame.kt`), and the `docs/mvp-baseline.md`
capacities table, and recomputes the derived bounds. The pairing, QR-payload,
control-frame,
media-crypto, and negotiation verifiers also re-read the values pinned in the
vector docs and the Rust pins (`src/pairing_binding.rs`,
`src/pairing_qr.rs`,
`tests/control_frame.rs`, `tests/media_crypto.rs`, and, for negotiation,
`src/control.rs`, `src/negotiation.rs`, and `tests/negotiation.rs`); the
media-key and media-header verifiers re-read the Rust pins in
`src/media_key.rs` and `tests/media_header_vector.rs`; all nine verifiers
additionally re-read their Kotlin counterparts:
`PairingTlsBindingVectorTest` (derived through the JVM `PairingTlsBinding`
mirror), `PairingQrVectorTest` (encoded through the JVM `PairingQr` mirror),
`ControlFrameVectorTest` (encoded through the JVM `ControlFrame`
mirror), `MediaCryptoVectorTest` (sealed through the JVM `MediaCrypto`
mirror), `MediaHeaderVectorTest` (whose header is encoded through the JVM
`MediaHeader` mirror), `MediaKeyVectorTest` (derived through the JVM
`MediaKey` mirror), for negotiation the `HelloNegotiation` mirror with
`HelloNegotiationVectorTest`, the `ReplayWindowVectorTest` and
`MediaSequenceVectorTest` pins (exercised through the JVM `ReplayWindow`
and `MediaSequence` mirrors), and the `MediaHeaderVectorTest` and
`MediaCryptoVectorTest` bound pins (exercised through the JVM `MediaHeader`
and `MediaCrypto` mirrors).
Each pinned value
must match the independent recomputation, so the documentation, the Rust and
Kotlin pins, and the Python verifier cannot drift apart.
Each script runs a `--self-test` mode and a check mode in CI; a schema
renumbering, layout reordering, label, salt, or byte-order change on either
side fails the job.

Deterministic audio tests also cover the provisional bounded channel mapper and
its callback source adapter. They do not qualify physical speaker positions or
OEM-specific channel routing.

They also cover nominal linear sample-rate conversion and phase continuity. They
do not qualify filter quality, drift correction, acoustic latency, or long-run
rate stability.

The source adapter tests cover atomic ppm adjustment publication and explicit
hard-resync handoff; they do not prove controller gains on a physical device.

## Network simulation

The protocol and audio crates should run against an in-memory virtual transport
with a deterministic clock. Inject:

- 0%, 1%, 3%, and 5% random loss;
- burst loss;
- 10–100 ms base delay;
- jitter, duplication, reordering, and bandwidth limits;
- control-channel loss while UDP remains reachable;
- address changes and session restart.

Physical WLAN tests are still required, but deterministic simulation should be
the first regression signal in CI.

### Current deterministic harness

The buildable harness in `tools/network-simulator` currently provides a virtual
monotonic clock, bounded in-flight event queue, seeded random and burst loss,
jitter, duplication, reorder delay, byte-counted bandwidth serialization,
queue-capacity pressure, and bounded sender-side socket-buffer backpressure.
Its audio scenario accepts an explicit complete media datagram size bounded by
the protocol limit and uses the negotiated 10/20 ms frame timing model. A
single-stream scheduler experiment can also release frames in fixed batches of
up to eight, at the capture time of each batch's final frame. This idealized
model compares burst release with per-frame release over the same virtual link;
it does not model encoder or sender queues, pacing, reconnects, or stop drain.
Its adaptive jitter input remains the simulated link-delay deviation, so it does
not measure arrival-spacing jitter caused by the batched sender. In the built-in
51-frame lossless comparison, batches of four add three gated ticks (60 ms)
relative to individual release; both play all frames without PLC or resync.
This is a model result, not a physical latency measurement.
A seeded property walk (`scenario_property.rs`) drives that audio scenario
under random bounded profiles, first with loss, reorder, duplication, and
jitter alone and then with a finite serial link and a bounded sender-side
socket buffer, and asserts determinism, playout-or-PLC accounting,
submission conservation, serialization and backpressure accounting
cross-checked against an independent byte-credit model, and the bounded
late/duplicate arrival relations. The scheduler, adaptive-jitter-target,
mixer-membership, multi-stream, mixer-controller-membership, and
mixer-jitter-scheduler walks extend the same treatment: each varies the media
datagram across the protocol range and occasionally configures the finite
serial link and a bounded sender-side socket buffer, pinning the serialization
accounting (one datagram per scheduled copy) and the no-link/no-buffer
backpressure semantics on every report. Those walks (and the base
`scenario_property` walk) also reproduce `send_buffer_full_packets` and
`send_buffer_queued_bytes` exactly with an independent byte-credit model that
replays each scenario's submission timeline at the link bandwidth; the two
scheduler walks stop the tick loop as soon as every frame is consumed, so the
mixer-jitter-scheduler report now exposes `excess_latency_ms` (the wall-clock
delay beyond the nominal playout completion) to recover the exact completion
tick. The eight network-scenario fuzz targets assert the same serialization
and backpressure accounting on every accepted report, so adversarial inputs
exercise the identical invariants the seeded walks pin. A smoke-output
regression test
(`smoke_output.rs`) pins what the CI smoke gate actually prints: the seeded
runner is byte-for-byte deterministic, every data line parses into
`key=value` fields, and the report sections satisfy their cross-field
accounting invariants, including a shaped finite-link profile with a bounded
sender-side socket buffer that exercises backpressure end to end. A cross-crate
test exercises bounded packet parsing, reviewed AEAD authentication and replay
rejection, jitter/PLC decisions, controlled jitter resynchronization, the
non-realtime decode worker, and realtime PCM transfer. An independent integerized
occupancy model exercises bounded drift controller decisions and stream-local
hard-resynchronization requests; a seeded property walk
(`drift_scenario_property.rs`) and a `drift_scenario` fuzz target drive random
tick counts, source rates, initial occupancies, and controller parameters and
assert every accepted report stays deterministic, keeps every occupancy
observation within the bounded PCM queue, keeps the final requested ratio
within the configured cap, and keeps each hard resync exactly one low- or
high-side reset. A deterministic multi-stream mixer-drift scenario
(`simulate_mixer_drift`) now extends that loop to two to four independent
Phase 2 source streams, each with its own bounded controller, and a seeded
property walk (`mixer_drift_scenario_property.rs`) plus a
`mixer_drift_scenario` fuzz target assert the per-stream isolation property
on every report: every stream's occupancy stays within the bounded PCM
queue, every final ratio stays within the configured cap, every hard resync
is exactly one low- or high-side reset, every stream's report equals the
single-stream `simulate_drift` result for that stream's own configuration,
and a clean no-drift stream never requests a resynchronization while
uncorrectable siblings do. A separate deterministic case drops a valid
control envelope while an independent authenticated media path still reaches PCM.

A deterministic virtual-endpoint test now applies the shared network-domain
source-pin policy around the protected receiver pipeline. It verifies that
rejected input cannot pin, a changed endpoint is rejected before consuming
replay state, epoch rotation preserves the binding, failed session replacement
preserves it, and successful fresh-session replacement permits rebinding.
Separate loopback UDP tests exercise the same policy through real host sockets.
A libFuzzer target (`receiver_pipeline`) drives byte-selected in-order
deliveries, duplicates, tampered ciphertext with a valid-twin probe,
retired-epoch packets, and rotations through the same protected pipeline,
asserting every outcome, plaintext zeroing, decoded PCM, and the
authenticated, duplicate, rejected, and stream-reset counters against an
independent replay oracle and counter model.

The UDP-backed composition has a dedicated target (`udp_receiver_pipeline`)
that adds real loopback sockets and the fail-closed source pin to the same
byte-driven mix, asserting every poll outcome, pin state, decoded PCM, and
diagnostic counter against an independent pin, replay, and counter model:
a changed endpoint is rejected before any protected work and never moves
the pin, failed processing never binds an unbound source, and only a fresh
authenticated session clears the binding.

The media-session allocator ([ADR 0017](./adr/0017-control-reconnect-fresh-media-session.md))
pins the authenticated-reconnection supply boundary: a fresh session issues for
an authenticated identity, the full key context is never re-issued within a
pairing lifetime, the pairing/control composition path drops the pairing root
only after terminal revocation succeeds, explicit revocation clears cached
contexts, the bounded no-reuse record fails closed when full, and an integration
test wires the allocator into the receiver pipeline so packets
sealed under a retired session are rejected after a fresh session installs,
and a loopback test repeats the same rejection over a real UDP socket with
the allocator supplying root-bound grants for the pairing root and both
contexts. A control-domain integration test drives the whole reconnection
through `ControlStreamCoordinator`: control-channel loss arms the bounded reconnect
window while the live UDP path keeps admitting packets, the reconnected
transport installs a fresh token and repeats hello negotiation, the retired token
is rejected before allocation, the fresh token supplies a fresh context for the
re-admitted stream, and the receiver installs
it over the same socket so packets sealed under the retired session are
rejected while the fresh session's packets rebind and decode.

A deterministic control reconnect scenario now delays a command from the old
transport until after the replacement transport installs a fresh local token and
completes hello negotiation. The old token and stale completion are rejected,
while the same command through the fresh token is admitted.

A deterministic snapshot scenario now arms a bounded reconnect window after a
connection loss and then advances only the snapshot clock: a caller that polls
`desktop_snapshot_at` sees the projected remaining time count down and the
session retire to idle at the deadline, without a separate grace observation.
Reconnecting through the same entry point clears the projected countdown and
returns the session to ready.

A deterministic recovery scenario now drives a full renegotiation through the
same bridge entry point: connection loss keeps streams playing inside the armed
grace window, reconnecting before the deadline retires those streams and stops
the output, a fresh authenticated control session renegotiates, and a new
stream restarts and renders. A companion audit scenario retires the trusted
session on expiry while the consumed pairing record stays retained and is
projected as such, so the revocation path remains reachable.

A deterministic delayed-completion suite now proves the bridge fails closed
when a platform or lifecycle boundary moves between command acceptance and
execution. A first-stream start accepted before a connection loss is rejected
after the loss: the briefly started output and admitted stream are rolled back,
and reconnection returns to ready with no dangling pending command, so the same
start is admitted as a fresh action. A rotation accepted before an output fault
is rejected after the fault and rolls the mixer back to the previous identity,
so output recovery re-admits exactly the identity the coordinator still tracks
and a fresh rotation can be accepted again. A stop commits in the control
domain before the mixer removes the stream, because a removal cannot be rolled
back without the stream's decode pipeline: a stop accepted before an output
fault or a connection loss is rejected with both domains unchanged, the stream
keeps playing inside the reconnect grace window, and recovery re-admits the
same identity the coordinator still tracks.

Output recovery fails closed in both directions. The coordinator acknowledges
the restoration before the mixer recreates its backend, because recreation
cannot be rolled back: when the lifecycle retires (for example the control
session expires) while the output is still down, a later `recover_output` is
rejected with both domains unchanged and the mixer output still retired. When
the backend cannot be recreated after the coordinator committed, the
coordinator rolls back to `OutputUnavailable` so both domains keep agreeing
the output is still down and the retried recovery can succeed once the backend
is available again.

A fault during reconnect grace is represented honestly: the state machine
cannot move to `OutputUnavailable` from `Reconnecting`, so `monitor` surfaces
a control error, but the mixer already stopped the output and the bridge marks
its own output down, so the snapshot never claims an active output. Reconnecting
afterwards resolves to ready, retires the stream, and keeps the output down.
A reconnect-grace clock regression is force-expiry, not a transient error: the
coordinator retires the session and its streams on a time regression, so the
bridge retires the mixer with it. The snapshot therefore never claims a live
stream or an active output under an idle lifecycle.

A separate deterministic suite feeds the ADR 0016 adaptive jitter target
from virtual-link arrival jitter and the encoded-frame water level for one
stream and for two to four streams over one shared link, and a target-gated
scheduler scenario makes that target the playout decision: the scheduler
waits while fewer than the target frames are buffered, drains without
gating once no frames are in flight, and forces a playout when the gate
deadline expires, so the Phase 2 scheduler loop has deterministic,
bounded-latency evidence without a physical latency claim; property
walks, fuzz targets, and the CI smoke gate all assert the scenario's
completion stays within the explicit hard deadline
(`frames * (max_gate_ticks + 2) * frame_duration_ms` plus the
worst-case one-way network delay).

The application boundary is covered separately by
`receiver_pipeline_adaptive_target.rs`: `ReceiverStreamPipeline` and its UDP
wrapper opt in to the same bounded decision through
`decode_next_with_arrivals_pending`, publish gated-tick and forced-playout
telemetry into the per-stream diagnostics snapshot/export, and clear that
scheduler epoch on fresh-session, jitter-resynchronization, or explicit
disable paths. These tests prove protected packet admission, caller-owned
arrival-pending semantics, deadline forcing, and stream-local reset behavior;
they remain software scheduling evidence and do not qualify output-callback
integration, physical latency, or hardware jitter.

A deterministic fixed-slot mixer-membership scenario
(`mixer_membership_scenario.rs`) now drives the real `CommandDrivenMixer`
boundary from a multi-stream shared-link run: every stream's playout is
decoded to a finite PCM block and pushed into its mixer slot, the callback
renders the bus every tick, and a mid-session remove/reinsert exercises
membership churn over the shared link. The report carries shared-link
counters, per-stream jitter/PLC counters, per-slot underflow, refill-limit,
and discontinuity counters, and the published membership transitions, so a
slot starved by shared-link loss is shown to go silent without blocking the
other slots while the bus stays bounded and finite.

A deterministic controller-driven membership scenario
(`mixer_controller_membership_scenario.rs`) now ties the app-side admission
boundary to that same mixer over one shared link: every stream is admitted
through the real `MixerMembershipController`, playout pushes finite PCM into
the admitted slot queues, the callback renders the bus every tick, and a
mid-session remove/re-admit exercises churn. After every render the report
checks that the controller projection matches the mixer's actual slot table
exactly (active count, per-slot membership, and pending commands), so the
cross-domain invariant is shown to hold under shared-link loss and churn
while a starved slot never blocks the other slots. Bounded per-source gain
and mute scripts are applied through each admitted slot's real
`GainControlHandle`, which the scenario retains and clones into every
admission: a muted stream keeps consuming frames and the report asserts the
bus is exactly silent once every muted slot has rendered its bounded gain
ramp — the ramp advances only as the slot renders queued content, so a
starved slot may resume it without breaking the invariant — a gain event
publishes its target without stalling membership, and a target published
before the churn survives the remove/re-admit. The report also carries
bounded per-source quality ratios (PLC, late, reorder, duplicate,
PCM-underflow, and discontinuity in milli-units) derived exactly from the
raw counters, and unit and property coverage assert every ratio stays
within its bound while a clean link reports zero concealment. The scenario
is exercised at both ends of the Phase 2 stream range (two and four
independent sources) with the same churn profile, so the cross-domain
invariant keeps every admitted slot active and the bus finite.

A deterministic combined jitter-scheduler and mixer scenario
(`mixer_jitter_scheduler_scenario.rs`) ties ADR 0016 to that same fixed-slot
mixer over one shared link: each stream's adaptive target gates playout, the
gate deadline forces a playout once starvation crosses the configured
`max_gate_ticks`, and every played-out frame is decoded to a finite PCM block
and pushed into that stream's slot while the callback renders the bus every
tick. The report carries per-stream target and scheduler counters (gated
ticks, forced playouts) and per-slot underflow, refill-limit, and
discontinuity counters, so shared-link loss is shown to exercise both the
adaptive target and the gate deadline while a gated or starved slot never
blocks the other slots and the bus stays bounded and finite. Bounded
per-source gain and mute scripts are applied through each slot's real
`GainControlHandle`: a muted stream keeps consuming frames and the report
asserts the bus is exactly silent once every muted slot has rendered its
bounded gain ramp — the ramp advances only as the slot renders queued content,
so a starved slot may resume it without breaking the invariant — and a gain
event publishes its target without stalling playout, so per-source gain
control is exercised through the same lossy receiver chain. The report also
carries bounded per-source quality ratios (PLC, late, reorder, duplicate,
forced-playout, PCM-underflow, and discontinuity in milli-units) derived
exactly from the raw counters, and unit, property, and fuzz coverage assert
every ratio stays within its bound while a clean link reports zero
concealment and forced playouts. The scenario
is exercised at both ends of the Phase 2 stream range (two and four
independent sources) with a shared burst that starves every stream past the
gate deadline, so the four-stream upper bound keeps every slot active and
the bus finite. Completion is pinned to the same explicit hard deadline
by the property walks, fuzz targets, and CI smoke gate: reported
`excess_latency_ms` stays within `frames * (max_gate_ticks + 2) *
frame_duration_ms` plus the worst-case one-way network delay, so the
bounded-latency claim is enforced at the CI gate.

This is evidence for deterministic core behavior and host loopback composition
only. It models a bounded sender-side socket buffer as backpressure, but not
real OS socket-buffer behavior, TLS/socket reconnection, real ASRC/device
clocks, operating-system scheduling, NAT rebinding, or physical
network-interface changes, and it is not physical WLAN evidence.

## Stability and compatibility matrix

Before MVP release:

- 8-hour continuous playback on the reference matrix;
- 24-hour clock-drift soak before multi-source release;
- at least 500 connect/disconnect cycles;
- output-device unplug/replug;
- sleep/wake and user-session changes;
- Android lock, backgrounding, service recreation, projection revocation, and
  teardown races between outcome publication, reader exit, duplicate stops, and
  fresh starts delivered while the old service generation is retiring;
  read-error accounting for negative return codes, thrown read-call exceptions,
  and invalid positive sizes before sample access; rejection of negative capture
  evidence timestamps while nonnegative snapshot regressions clamp duration to
  zero and rebase the low-rate publication cadence; sequential and concurrent
  evidence-counter saturation without signed wraparound; injected ordinary exceptions
  in each final cleanup step; and
  exact bounded ordinary-failure counts with no exception text; and deferred
  propagation of fatal cleanup errors;
- representative Android OEMs across the supported baseline;
- Windows shared-mode sample rates and USB/Bluetooth output devices, including
  saturation tests for cumulative callback/render, capacity-fault, and
  stream-error status counters;
- private/public network profiles and firewall approval/denial.

### Paired lab soak

The paired audio lab has a host-paced soak for this matrix. It is software
evidence for one emulator or device on one host. It is not the 8-hour playback
or 24-hour drift qualification, which still need the reference matrix.

Procedure:

1. Install both audio-lab debug APKs, build the playback listener, and map the
   control port with `adb reverse tcp:47610 tcp:47610`.
2. Run the soak harness described in [Development](development.md) with a
   planned duration. It starts the listener at zero receiver volume, starts a
   paired capture of the lab's continuous test tone on Android, and keeps both
   until the duration ends.
3. Keep the dated report: per-minute accepted, decoded, concealed, late, and
   resynchronization-dropped counts; the raw cumulative accepted/decoded/error
   counters and jitter-buffer occupancy observed at each status line; the Android
   sender's cumulative and interval packet counts; the session count; and the
   host load.

The Android side ends the run with a failure as soon as its capture leaves the
active state, so a dropped session is reported rather than hidden by a
reconnection. The harness fails when the listener reports an ended session
before the planned duration.

Reading the report:

- Late packets, concealment, and resynchronization drops are receiver
  decisions. A loaded host can cause them without network loss, so compare runs
  only under comparable load.
- The drift estimate is the least-squares slope of the reported jitter-buffer
  occupancy over the longest interval without concealment or resynchronization,
  converted with the frame duration. Occupancy is sampled once per status line,
  about every five seconds, so a short run reveals only drift of a few hundred
  parts per million or more. A slope within the sampling noise is reported as
  inconclusive, not as zero drift, and a run without such an interval reports
  no estimate.
- The report's per-sample table is the source data for that estimate. The
  per-minute table is a presentation summary and should not be used to recompute
  the slope when the first or last minute is partial.
- Emulator audio may follow the host clock, so an emulator run does not
  establish the drift of a physical phone or a WLAN link.
- Android packet counts are local completed UDP sends, while listener accepted
  counts are authenticated datagrams observed by the desktop process. The
  report shows both timelines but does not subtract them into a packet-loss
  percentage: their start/stop and drain windows are not identical, and the
  counters do not share a clock.

On 2026-12-07, the API 37 x86_64 `Medium_Phone_API_37.0` emulator completed a
65-second fixed-playout loopback soak over ADB-reversed control. Android reported
3,222 sends; the listener observed 3,232 authenticated packets, decoded 3,228
frames, and reported no concealment, late packets, or resynchronization drops.
The 64-second clean occupancy interval estimated about +546 ppm sender-ahead
drift. This single emulator/host sample is coarse evidence only; emulator and
host clocks, sparse occupancy samples, and the short interval do not establish
physical-device drift or the 8-hour playback / 24-hour drift qualification.

Later on 2026-12-07, two 120-second runs used the same API 37 x86_64 AVD,
60 ms startup buffer, and receiver volume 0. Fixed playout accepted 5,956
packets and decoded 5,941 with no concealment, late packets, or resynchronization
drops; its clean occupancy trend was +4.6 frames/min, about +1,535 ppm. Adaptive
playout accepted 5,975 and decoded 5,969 with the same zero disturbance counts;
its trend was +1.5 frames/min, about +502 ppm. A repeated adaptive run later
accepted 5,974 and decoded 5,968, again with zero disturbance counts, and
estimated +1.6 frames/min, about +526 ppm. A repeated fixed run later that
day accepted 5,974 and decoded 5,970, again without those disturbance counts,
but reported an inconclusive +0.27 frames/min trend. Its raw occupancy timeline
is retained in `.dev/paired-lab-soak-120s.md`. The difference between repeated
adaptive estimates is small, while the earlier fixed estimate is much larger;
this is not enough to claim a controller benefit. They are software observations
on one emulator and host, not evidence for physical-device clock drift or the
8-hour/24-hour qualification.

The same fixed configuration completed a 480-second run later that day. The
listener accepted 23,983 packets and decoded 23,971; it reported three concealed
frames and two late packets, all before approximately 55 seconds, then no new
disturbance for the remaining 430 seconds. Buffer occupancy stayed between 9 and
11 frames in that clean interval, with an inconclusive +0.04 frames/min trend.
This longer run strengthens the software-path observation but still does not
qualify the reference matrix or physical clock drift.

## CI versus hardware-in-the-loop

CI should run pure protocol/audio logic, fuzz targets, virtual network tests,
serialization vectors, UI tests, lint, format, type checks, and cross-platform
builds. It should not claim to validate physical audio latency without hardware.

Hardware-in-the-loop tests should run on a documented lab matrix and publish
artifacts containing raw metrics, configuration, software versions, and failure
classification.

The first Windows CPAL silent-output smoke is recorded in
[2026-07-17 Windows CPAL smoke](./measurements/2026-07-17-windows-cpal-smoke.md).
It validates callback observation only, not a latency target.

A subsequent read-only endpoint enumeration is recorded in
[2026-07-18 Windows CPAL probe](./measurements/2026-07-18-windows-cpal-probe.md).
It validates only current WASAPI endpoint/default-format discovery and does not
open an output stream.

A current-default silent stream run is recorded in
[2026-07-18 Windows CPAL smoke](./measurements/2026-07-18-windows-cpal-smoke.md).
It confirms the bounded callback observation path only, not latency or output
device qualification.

## Resource and power acceptance

The Android sender must record CPU, memory, thermal state, and battery impact
while the screen is locked. The desktop must record CPU, memory, thread count,
network rate, and output callback underruns. “Recorded” is not an acceptance
criterion by itself; the release plan must set thresholds after the first PoC
establishes a realistic baseline.
