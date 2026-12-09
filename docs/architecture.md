# Design overview

SoniMesh has one first-version workflow: an Android phone sends permitted
playback audio over the local network to a Windows PC. The PC plays it through
one selected output alongside its ordinary system audio.

## Audio path

```text
Android capture -> Opus encode -> protected UDP
    -> authenticate -> bounded jitter buffer -> Opus decode
    -> output format / clock adjustment -> PCM queue -> CPAL output
```

A reliable authenticated control connection handles pairing and start/stop.
The interfaces show state and send occasional commands; they do not carry audio.
The [security model](security-model.md) and [protocol reference](protocol/README.md)
define the trust and wire contracts.

## Ownership

| Component | Responsibility |
| --- | --- |
| Android foreground service | Capture permission, audio capture, encoding, sending, and cleanup |
| Desktop receiver | One connection, packet validation, buffering, decoding, and output lifecycle |
| Desktop output callback | Read prepared PCM, apply bounded volume/fade work, and fill the output |
| Android and desktop UI | Connection controls, start/stop, output selection, volume, and clear errors |

These are runtime responsibilities. They do not require a separate framework,
generic owner type, or independently configurable subsystem for every step.

## Constraints worth keeping

- The output callback must not allocate, block, lock, decode, log, access the
  network, enumerate devices, or invoke UI IPC.
- Packets and queues have size limits and defined overflow behavior. Discard
  stale audio instead of accumulating an ever-growing playback delay.
- Authentication succeeds before replay state advances or audio reaches Opus.
- Capture revocation and stop release resources. Reconnection cannot reuse
  expired capture permission or previously consumed key/nonce contexts.
- Output format conversion and basic clock-drift handling stay outside the
  callback. One fixed buffering policy is sufficient for the initial workflow.

## Scope and implementation

The local-network workflow uses one source, one output, one connection method
based on an invitation, and one default audio profile. The desktop Bluetooth
experiment delegates playback to Windows and does not feed the local-network
audio pipeline. Experimental Linux and macOS builds reuse the same CPAL pipeline
and listener lifecycle; they do not implement the Windows Bluetooth experiment.
Build and installation checks do not establish physical playback support on
those systems. Multiple sources, automatic discovery, and adaptive modes remain
optional future work with no delivery commitment.

The repository contains more general components and separate experiments.
Their presence does not make them prerequisites for the single-source workflow.
The current shell starts a separate lab listener; this document describes
responsibility boundaries, not a claim that the final product is integrated.

Retain useful existing code and tests. Prefer a direct composition of the working
path, and introduce an abstraction when a concrete current requirement needs it.
