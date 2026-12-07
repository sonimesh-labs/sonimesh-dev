# ADR 0001: Core workspace boundaries

- Status: Accepted for feasibility work
- Date: 2026-07-14

## Context

SoniMesh needs testable protocol and audio logic before Android, Windows, UI, and
security implementation choices settle. The realtime callback and hostile
network boundary also require constraints that UI or platform frameworks must
not weaken.

## Decision

Use a Rust 2024 workspace with six narrow crates matching the architecture:

- `sonimesh-protocol` owns bounded wire primitives, not sockets or crypto;
- `sonimesh-network` owns ordered authenticated ingress, not decoding;
- `sonimesh-audio` owns fixed-capacity audio containers and DSP primitives;
- `sonimesh-platform` owns adapter contracts and an optional measured Windows
  adapter, not a selected release backend;
- `sonimesh-diagnostics` owns atomic counters and redaction;
- `sonimesh-app` owns control-domain lifecycle and later Tauri commands.

New dependencies require a concrete implementation need and must not cross
these dependency boundaries. Platform-specific experiments remain confined to
their adapter or tool boundary. The Android and desktop UI projects remain gated
until their platform ADRs have enough prototype evidence to select build/runtime
dependencies.

An isolated desktop output-probe shell may use Tauri 2 outside the shared Rust
workspace to exercise CPAL enumeration and an explicitly requested short test
tone on a selected endpoint. It does not claim a receiver or change the system
default output. The main
desktop preview remains synthetic until a real session owner exists. Tauri and
webview dependencies remain outside the six shared crates.

The output probe can launch a separately built lab listener alongside its own
executable; debug builds may fall back to the checkout's debug listener. This
does not bundle the listener, connect the main desktop shell, or promote the
fixed lab invitation to production pairing.
The experimental child-process controller is a separate tool library shared by
desktop hosts. It manages only the lab listener and its status; it does not add
Tauri or a production receiver to the shared core crates.
The Windows controlled-lab build script may assemble the main desktop shell,
playback-enabled listener, and Android debug lab APK in one local directory.
This is a developer experiment with the public lab identity, not a signed
installer, production receiver, or release artifact.

The repository enforces the current direct Rust dependency graph with
`tools/check_workspace_boundaries.py`, which reads `cargo metadata --no-deps`.
It allows only the documented internal edges among the six `sonimesh-*` crates
and rejects direct Tauri/webview, Vue, and Android/JNI/NDK dependencies in that
foundation. CI runs the check before formatting, linting, and tests. Any future
boundary change must update this ADR and the guard in the same change; the guard
does not establish source-level realtime safety or validate platform behavior.

## Security implications

Unauthenticated packet parsing is allocation-free and bounded. The network API
orders authentication before replay-window mutation and does not expose payloads
to a decoder on failure. No placeholder cipher or pairing code is accepted as a
security implementation.

## Validation evidence

Unit tests cover byte order, header extensions and limits, replay decisions,
authentication ordering, bounded jitter/PCM behavior, redaction, and lifecycle
transitions. CI repeats format, Clippy, and tests on Windows and Linux.

Platform audio timing, Android lifecycle, cryptographic vectors, and physical
latency remain unvalidated and cannot be inferred from these tests.

## Rollback plan

Adapters may replace internal algorithms without moving platform/UI dependencies
into shared crates. If another language is required for a platform boundary, keep
the wire vectors and ownership rules and replace only the affected adapter.
