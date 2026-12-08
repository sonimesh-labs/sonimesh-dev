package com.sonimesh.opusspike

import com.sonimesh.sender.protocol.PairingQr

internal data class SharingInvitation(val text: String, val address: String)

/** Everyday connections require a complete desktop invitation, including its assigned media port. */
internal fun parseSharingInvitation(text: String): SharingInvitation? {
    var raw: ByteArray? = null
    return try {
        val parsed = parseLabInvitationText(text)
        raw = parsed.payload
        require(parsed.mediaPort != null)
        val decoded = PairingQr.decode(parsed.payload)
        try {
            require(parseLabAddress(decoded.controlHost) != null)
            SharingInvitation(text.trim(), decoded.controlHost)
        } finally {
            decoded.pairingId.fill(0)
            decoded.pairingSecret.fill(0)
            decoded.desktopTlsSpki.fill(0)
        }
    } catch (_: IllegalArgumentException) {
        null
    } finally {
        raw?.fill(0)
    }
}
