package com.sonimesh.opusspike

import android.content.Context
import java.text.NumberFormat

internal fun Context.localizedNumber(value: Number): String =
    NumberFormat.getNumberInstance(resources.configuration.locales[0]).format(value)

internal fun Context.localizedPercent(value: Int): String =
    NumberFormat.getPercentInstance(resources.configuration.locales[0]).format(value / 100.0)

internal fun Context.phoneAudioText(status: LabPhoneAudioStatus?): String = when (status?.state) {
    null -> labText("Phone audio: —")
    LabPhoneAudio.Off -> labText("Phone audio: off for this capture")
    LabPhoneAudio.Starting -> labText("Phone audio: starting…")
    LabPhoneAudio.Playing -> getString(R.string.phone_audio_playing_value, localizedNumber(status.playedFrames.coerceAtLeast(0) / 48_000))
    LabPhoneAudio.Unavailable -> getString(R.string.phone_audio_unavailable_value)
}

/** The status store and exported evidence retain their canonical messages. */
internal fun Context.invitationFeedback(message: String): String? {
    if (!message.startsWith("Invitation applied.")) return null
    val parts = mutableListOf(getString(R.string.invitation_applied))
    Regex("UDP port set to ([0-9]+)\\.").find(message)?.let {
        parts += getString(R.string.invitation_udp_port, it.groupValues[1])
    }
    parts += labText(if (message.contains(" UDP uses the same address.")) " UDP uses the same address." else " Check the desktop IPv4 for UDP separately.")
    Regex("Control TCP port ([0-9]+)\\.").find(message)?.let {
        parts += getString(R.string.invitation_control_port, it.groupValues[1])
    }
    return parts.joinToString(" ")
}
