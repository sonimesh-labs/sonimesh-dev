package com.sonimesh.opusspike

import android.Manifest

internal enum class SharingPhase { Welcome, Ready, Authorizing, Cancelling, Cancelled, Connecting, Sharing, Silent, Reconnecting, Stopping, Ended, Attention }

internal fun sharingPermission(message: String): String? = when (message) {
    "Microphone permission is required for playback capture." -> Manifest.permission.RECORD_AUDIO
    "Notification permission is required to show capture controls. Enable it in app settings and try again." -> Manifest.permission.POST_NOTIFICATIONS
    "Camera permission was not granted. Allow camera access to scan an invitation, or paste it instead." -> Manifest.permission.CAMERA
    else -> null
}

/** Translate the existing bounded service messages in one place; unknown states never claim playback. */
internal fun sharingPhase(
    hasInvitation: Boolean,
    admissionBusy: Boolean,
    serviceActive: Boolean,
    signal: LabSignalState?,
    message: String,
    stopping: Boolean = false,
    cancellationPending: Boolean = false,
): SharingPhase {
    if (cancellationPending && admissionBusy) return SharingPhase.Cancelling
    if (stopping && admissionBusy || message.startsWith("Stopping capture") && admissionBusy) return SharingPhase.Stopping
    if (admissionBusy) {
        if (!serviceActive) return SharingPhase.Authorizing
        if (message.startsWith("Desktop connection lost.")) return SharingPhase.Reconnecting
        if (message.startsWith("Connecting") || message.startsWith("Desktop listener is not ready.") ||
            message.startsWith("Preparing audio")) return SharingPhase.Connecting
        if (message.startsWith("Capturing") || message.startsWith("Desktop connection restored.") ||
            message.startsWith("No capturable audio") || message.startsWith("Capture signal")) {
            return if (signal == LabSignalState.Silent) SharingPhase.Silent else SharingPhase.Sharing
        }
        return SharingPhase.Attention
    }
    if (message.startsWith("Capture stopped")) return SharingPhase.Ended
    if (message.startsWith("Capture start cancelled") || message.startsWith("Screen capture consent was not granted")) return SharingPhase.Cancelled
    val ordinary = message == "Idle" || message.startsWith("Capture service is not running") ||
        message.startsWith("Invitation") || message.startsWith("Restored") || message.startsWith("Saved lab")
    if (!ordinary) return SharingPhase.Attention
    return if (hasInvitation) SharingPhase.Ready else SharingPhase.Welcome
}
