# Fuzz targets

This independent workspace tests protocol parsing, protected ingress, audio
buffers, and lifecycle behavior without adding LibFuzzer to the product.
Target names match the manifest, runnable commands, and finite CI smoke.

## Targets

- `control_frame`
- `adaptive_jitter_target`
- `media_packet`
- `nominal_resampler`
- `polyphase_resampler`
- `channel_mapper`
- `peak_limiter`
- `drift_controller`
- `drift_scenario`
- `mixer_drift_scenario`
- `fixed_slot_mixer`
- `mixer_membership`
- `mixer_jitter_scheduler`
- `mixer_jitter_scheduler_4s`
- `mixer_controller_membership`
- `multi_stream`
- `multi_stream_jitter_target`
- `jitter_scheduler`
- `jitter_target`
- `target_gated_playout`
- `mixer_membership_scenario`
- `protected_media_ingress`
- `pairing_binding`
- `pairing_qr`
- `pairing_proof`
- `untrusted_control_stream`
- `negotiation`
- `control_stream_coordinator`
- `control_to_mixer`
- `replay_window`
- `pairing_invitation`
- `reconnect_grace`
- `mixer_output_controller`
- `mixer_membership_controller`
- `receiver_output_controller`
- `pcm_render_source`
- `receiver_pipeline`
- `udp_receiver_pipeline`
- `media_session_sender`
- `export_retention_journal`
- `media_session_allocator`
- `stream_decode_worker`
- `stream_format_adapter`
- `native_opus_decode`

## Run a target

From this directory, install the pinned toolchain and choose the target relevant
to your change. `-max_len` limits input size; local runs continue until stopped.
Use a finite `-runs` value when a bounded smoke run is intended.

```text
rustup toolchain install nightly-2026-07-18 --component rust-src
cargo +nightly-2026-07-18 install cargo-fuzz --version 0.13.2 --locked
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
cargo +nightly-2026-07-18 fuzz run stream_decode_worker -- -max_len=64
cargo +nightly-2026-07-18 fuzz run stream_format_adapter -- -max_len=1024
cargo +nightly-2026-07-18 fuzz run native_opus_decode -- -max_len=1200
```

CI runs these targets with a finite execution limit on Linux. This is regression
smoke coverage, not sustained fuzzing or hardware validation. Native Opus targets
also require CMake and a C/C++ toolchain; see the [build guide](../docs/build.md).
Corpus, artifacts, coverage, and build outputs are ignored.
