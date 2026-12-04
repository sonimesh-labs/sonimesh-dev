package com.sonimesh.opusspike

import org.junit.Assert.assertEquals
import org.junit.Test

class LabPhoneAudioTest {
    @Test
    fun describesEachStateWithoutAudioData() {
        assertEquals("Phone audio: —", describePhoneAudio(null))
        assertEquals("Phone audio: off for this capture", describePhoneAudio(LabPhoneAudioStatus(LabPhoneAudio.Off)))
        assertEquals("Phone audio: starting…", describePhoneAudio(LabPhoneAudioStatus(LabPhoneAudio.Starting)))
        assertEquals(
            "Phone audio: playing (1s played)",
            describePhoneAudio(LabPhoneAudioStatus(LabPhoneAudio.Playing, playedFrames = 48_000)),
        )
        assertEquals(
            "Phone audio: playing (0s played)",
            describePhoneAudio(LabPhoneAudioStatus(LabPhoneAudio.Playing, playedFrames = -5)),
        )
        assertEquals(
            "Phone audio: unavailable (write failed). Desktop sending continues.",
            describePhoneAudio(LabPhoneAudioStatus(LabPhoneAudio.Unavailable, "write failed")),
        )
        assertEquals(
            "Phone audio: unavailable (no reason reported). Desktop sending continues.",
            describePhoneAudio(LabPhoneAudioStatus(LabPhoneAudio.Unavailable)),
        )
    }

    @Test
    fun boundsTheUnavailableReason() {
        val text = describePhoneAudio(LabPhoneAudioStatus(LabPhoneAudio.Unavailable, "x".repeat(500)))
        assertEquals("Phone audio: unavailable (" + "x".repeat(80) + "). Desktop sending continues.", text)
    }
}
