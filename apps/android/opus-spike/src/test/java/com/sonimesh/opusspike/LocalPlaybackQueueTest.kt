package com.sonimesh.opusspike

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class LocalPlaybackQueueTest {
    private fun frame(vararg samples: Short) = shortArrayOf(*samples)

    @Test
    fun encoderBackpressureDoesNotReplayTheSameCaptureFrame() {
        val queue = LocalPlaybackQueue(capacity = 3, samplesPerFrame = 1)
        val original = frame(7)
        repeat(4) {
            assertFalse(submitCapturedFrame(encode = { false }, replay = { queue.offer(original) }))
        }
        assertNull(queue.take(0))
        assertTrue(submitCapturedFrame(encode = { true }, replay = { queue.offer(original) }))
        assertTrue(submitCapturedFrame(encode = { true }, replay = { queue.offer(frame(9)) }))
        assertArrayEquals(original, queue.take(10))
        assertArrayEquals(frame(9), queue.take(10))
        assertNull(queue.take(0))
    }

    @Test
    fun copiesFramesInOrderAndRecyclesSlots() {
        val queue = LocalPlaybackQueue(capacity = 2, samplesPerFrame = 2)
        assertFalse(queue.offer(frame(1, 2)))
        assertFalse(queue.offer(frame(3, 4)))
        val first = requireNotNull(queue.take(10))
        val second = requireNotNull(queue.take(10))
        assertArrayEquals(frame(1, 2), first)
        assertArrayEquals(frame(3, 4), second)
        queue.release(first)
        queue.release(second)
        assertFalse(queue.offer(frame(5, 6)))
        val recycled = requireNotNull(queue.take(10))
        assertSame(first, recycled)
        assertArrayEquals(frame(5, 6), recycled)
    }

    @Test
    fun skipsAheadWhenAllSlotsAreUnpublished() {
        val queue = LocalPlaybackQueue(capacity = 2, samplesPerFrame = 1)
        queue.offer(frame(1))
        queue.offer(frame(2))
        assertFalse(queue.offer(frame(3)))
        assertArrayEquals(frame(2), queue.take(10))
        assertArrayEquals(frame(3), queue.take(10))
    }

    @Test
    fun dropsTheFrameWhenTheOnlySlotIsBeingPlayed() {
        val queue = LocalPlaybackQueue(capacity = 1, samplesPerFrame = 1)
        queue.offer(frame(1))
        val inFlight = requireNotNull(queue.take(10))
        assertTrue(queue.offer(frame(2)))
        assertNull(queue.take(10))
        queue.release(inFlight)
        assertFalse(queue.offer(frame(3)))
        assertArrayEquals(frame(3), queue.take(10))
    }

    @Test
    fun clearDiscardsUnpublishedFrames() {
        val queue = LocalPlaybackQueue(capacity = 3, samplesPerFrame = 1)
        queue.offer(frame(1))
        queue.offer(frame(2))
        assertEquals(2, queue.clear())
        assertNull(queue.take(10))
        queue.offer(frame(3))
        assertArrayEquals(frame(3), queue.take(10))
    }

    @Test
    fun rejectsInvalidShapesAndDoubleRelease() {
        assertThrows(IllegalArgumentException::class.java) { LocalPlaybackQueue(0, 1) }
        assertThrows(IllegalArgumentException::class.java) { LocalPlaybackQueue(1, 0) }
        val queue = LocalPlaybackQueue(capacity = 1, samplesPerFrame = 2)
        assertThrows(IllegalArgumentException::class.java) { queue.offer(frame(1)) }
        queue.offer(frame(1, 2))
        queue.release(requireNotNull(queue.take(10)))
        assertThrows(IllegalStateException::class.java) { queue.release(frame(9, 9)) }
    }
}
