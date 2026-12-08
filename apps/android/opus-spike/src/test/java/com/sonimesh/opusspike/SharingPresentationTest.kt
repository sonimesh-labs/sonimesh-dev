package com.sonimesh.opusspike

import android.Manifest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SharingPresentationTest {
    @Test fun settingsRecoveryOnlyAppliesToExplicitPermissionFailures() {
        assertEquals(Manifest.permission.RECORD_AUDIO, sharingPermission("Microphone permission is required for playback capture."))
        assertEquals(Manifest.permission.POST_NOTIFICATIONS, sharingPermission("Notification permission is required to show capture controls. Enable it in app settings and try again."))
        assertEquals(Manifest.permission.CAMERA, sharingPermission("Camera permission was not granted. Allow camera access to scan an invitation, or paste it instead."))
        assertNull(sharingPermission("Screen capture consent was not granted."))
        assertNull(sharingPermission("Desktop connection failed."))
    }

    @Test fun invitationDoesNotClaimAConnection() {
        assertEquals(SharingPhase.Welcome, phase("Idle", invited = false, busy = false))
        assertEquals(SharingPhase.Ready, phase("Invitation ready. Tap Start sharing to connect.", busy = false))
    }

    @Test fun permissionAndServiceAdmissionDoNotClaimAudio() {
        assertEquals(SharingPhase.Authorizing, sharingPhase(true, true, false, null, "Idle"))
        assertEquals(SharingPhase.Connecting, phase("Connecting to the desktop listener…"))
        assertEquals(SharingPhase.Connecting, phase("Desktop listener is not ready. Retrying connection…"))
        assertEquals(SharingPhase.Connecting, phase("Preparing audio capture and encoder…"))
    }

    @Test fun staleSignalCannotMaskConnectionLossOrStop() {
        assertEquals(SharingPhase.Reconnecting, phase("Desktop connection lost. Reconnecting while capture continues…", signal = LabSignalState.Detected))
        assertEquals(SharingPhase.Stopping, phase("Stopping capture…", signal = LabSignalState.Detected))
        assertEquals(SharingPhase.Ended, phase("Capture stopped.", busy = false, signal = LabSignalState.Detected))
    }

    @Test fun silenceAndFailuresRemainActionable() {
        assertEquals(SharingPhase.Silent, phase("No capturable audio detected. The source may be silent or capture-limited.", signal = LabSignalState.Silent))
        assertEquals(SharingPhase.Sharing, phase("Capturing audio and sending to desktop.", signal = LabSignalState.Detected))
        assertEquals(SharingPhase.Attention, phase("Desktop connection failed.", busy = false))
        assertEquals(SharingPhase.Attention, phase("Encoder has not produced audio packets despite input."))
        assertEquals(SharingPhase.Attention, phase("Unknown future state"))
    }

    @Test fun cancelledConsentAllowsExplicitRetry() {
        assertEquals(SharingPhase.Cancelled, phase("Capture start cancelled.", busy = false))
        assertEquals(SharingPhase.Cancelled, phase("Screen capture consent was not granted.", busy = false))
        assertEquals(SharingPhase.Cancelling, sharingPhase(true, true, false, null, "Capture start cancelled.", cancellationPending = true))
    }

    private fun phase(message: String, invited: Boolean = true, busy: Boolean = true, signal: LabSignalState? = null) =
        sharingPhase(invited, busy, busy, signal, message)
}
