package com.sonimesh.opusspike

import org.junit.Assert.assertEquals
import org.junit.Test

class ForegroundNotificationTest {
    @Test
    fun signalRemainsDistinctFromConnectionAndMute() {
        val (compact, expanded) = foregroundNotificationText(
            "Trying to reconnect", "Sending muted", "Capture signal detected",
        )
        assertEquals("Trying to reconnect · Sending muted", compact)
        assertEquals("$compact\nCapture signal detected", expanded)
        val (restored, silent) = foregroundNotificationText(
            "Sharing phone audio", null, "No capturable audio detected",
        )
        assertEquals("Sharing phone audio", restored)
        assertEquals("$restored\nNo capturable audio detected", silent)
    }
}
