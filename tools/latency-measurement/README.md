# Latency measurement

Generate an MLS reference signal and estimate offsets in recorded WAVE files.
Run `cargo run -p sonimesh-latency-measurement -- --help` from the repository
root for supported commands.

Use a common recording clock for source and output. Software timestamps from
two devices alone do not establish end-to-end latency. Keep the recording setup,
device formats, and run conditions with any reported result.
