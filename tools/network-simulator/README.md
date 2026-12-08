# Network simulator

Deterministic loss, jitter, reorder, and clock scenarios for the audio pipeline.
Run the built-in scenarios from the repository root:

```powershell
cargo run -p sonimesh-network-simulator
```

The separate `udp-impairment-relay` binary applies impairments to live lab
traffic. Its results include host scheduling effects and are not deterministic
physical-network measurements. Use `--help` for its command-line options.
