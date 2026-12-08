# Control schemas

`control.proto` defines low-rate hello/capability exchange, start/stop commands,
stream status, and structured errors. The schema runs inside an authenticated
control session; it does not itself authenticate a peer.

Rust generation uses the vendored `protoc` in `sonimesh-protocol`. Generated
source is not checked in. The [control frame vectors](../docs/protocol/control-frame-vectors.md)
and [limits](../docs/protocol/limits.md) define version-one encodings and bounds.
