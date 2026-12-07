package com.sonimesh.opusspike

import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit

/** Offers the original capture once, after the encoder accepts this frame. */
internal inline fun submitCapturedFrame(
    encode: () -> Boolean,
    replay: () -> Unit,
): Boolean {
    if (!encode()) return false
    replay()
    return true
}

/**
 * Pooled hand-off of full PCM frames from capture to phone playback.
 *
 * One producer copies into a free slot. When every slot is busy it reuses the
 * oldest unpublished frame, so phone playback may skip ahead but never grows a
 * backlog. The consumer returns each slot with [release].
 */
internal class LocalPlaybackQueue(capacity: Int, val samplesPerFrame: Int) {
    private val free = ArrayBlockingQueue<ShortArray>(capacity)
    private val ready = ArrayBlockingQueue<ShortArray>(capacity)

    init {
        require(capacity > 0 && samplesPerFrame > 0)
        repeat(capacity) { free.add(ShortArray(samplesPerFrame)) }
    }

    /** Copies one frame; returns true when nothing was queued because all slots were in use. */
    fun offer(source: ShortArray): Boolean {
        require(source.size >= samplesPerFrame)
        val slot = free.poll() ?: ready.poll() ?: return true
        System.arraycopy(source, 0, slot, 0, samplesPerFrame)
        ready.offer(slot)
        return false
    }

    /** Waits for the oldest unpublished frame, or returns null after [timeoutMillis]. */
    fun take(timeoutMillis: Long): ShortArray? = ready.poll(timeoutMillis, TimeUnit.MILLISECONDS)

    fun release(frame: ShortArray) {
        check(free.offer(frame)) { "playback slot returned twice" }
    }

    /** Discards unpublished frames and returns how many were dropped. */
    fun clear(): Int {
        var dropped = 0
        while (ready.poll()?.also { free.offer(it) } != null) dropped++
        return dropped
    }
}
