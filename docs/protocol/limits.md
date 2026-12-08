# Protocol limits

These are existing implementation bounds, not a promise to support every format
or multiple sources in the product. `tools/check_media_limits.py` checks the
shared numeric contract against Rust and Kotlin.

| Boundary | Current hard bound | Policy |
| --- | ---: | --- |
| Media fixed header | 36 bytes | Reject truncated input |
| Media extended header | 128 bytes | Reject larger declared header |
| Complete media datagram | 1,200 bytes | Reject before authentication/allocation |
| Control Protobuf frame | 64 KiB | Reject before Protobuf decoding |
| Control frame prefix | 4 bytes | Reject truncated length |
| Control start stream | 8–192 kHz, 1–8 channels, 10/20 ms | Reject invalid parameters |
| Control detail | 512 bytes | Reject over-long UTF-8 detail |
| Protected media plaintext | 1,148 bytes | Reserve 16 bytes for Poly1305 tag |
| Encrypted payload with fixed header | 1,164 bytes | Extensions reduce available payload |
| Replay window | 64 packets | Reject authenticated duplicate or too-old packet |
| Pairing QR payload | 834 bytes | Host 1–255 bytes; DER SPKI 32–512 bytes |
| Retained media identities per pairing | 16 entries | Require fresh pairing root when full |

The first-version product uses one source. Internal format ranges and stream
tables do not expand that scope. See the [security model](../security-model.md)
and [wire vectors](README.md) before changing any bound or encoding.
