# Security

Audio belongs on the user's local network. SoniMesh does not need a cloud relay
or an audio upload service. A local network still requires peer authentication:
an address or discovered name does not establish trust.

## Experimental build

The current audio lab uses a fixed public test identity and invitation data.
These fixtures exercise the transport but do not authenticate a private device.
Use that build only on a controlled test network. It must not be promoted to a
normal-use build by changing its label or hiding its experimental controls.

## Connection design

The intended initial connection method is a short-lived invitation transferred
from the desktop to the phone. Its QR/payload contains the desktop public-key
pin, address, and a one-time high-entropy pairing secret.

Android pins the TLS 1.3 peer to that invitation. Both sides verify the existing
role-separated, exporter-bound proofs before releasing the derived media root.
An IP address, discovery record, or one-sided six-digit code cannot replace this
exchange. Invitation expiry, attempt limits, cancellation, and failure cleanup
remain enforced.

A first version may require a new invitation for each connection. Remembering
trusted devices is a separate feature; if long-term private material is stored,
use Android Keystore or an OS-protected Windows store and provide removal of
stored trust. Do not persist secrets as ordinary application preferences.

## Audio protection

Reuse the version-one ChaCha20-Poly1305, HKDF, and TLS-binding contracts in the
[protocol reference](protocol/README.md). Their exact encodings and test vectors
remain authoritative; this overview does not define a new cryptographic scheme.

- Authenticate the complete media header and payload.
- Keep keys/nonces unique across session, stream, direction, epoch, and sequence.
  Sequence exhaustion or reconnection must never silently reuse a context.
- Advance replay state only after successful authentication.
- Bound packet and control-frame lengths before decoding. Reject malformed
  authenticated Opus input too; a paired peer can be faulty or compromised.
- Bind the UDP source only after protected admission. A changed source endpoint
  requires a fresh authenticated media session.
- Keep decoding, network I/O, and error reporting outside the output callback.

The [limits table](protocol/limits.md) records the existing numeric bounds.

## Data and failure handling

Do not log or export keys, invitation secrets, plaintext audio, or unnecessary
stable identifiers. Diagnostic output uses bounded, redacted metadata. Stop,
revocation, and terminal connection failure retire the corresponding resources
and session material.

The normal-use build must replace public fixtures with private identity and
fresh invitation material, connect the real authentication flow, and pass the
relevant cross-language security tests. A document reorganization does not
establish that these requirements have been implemented.
