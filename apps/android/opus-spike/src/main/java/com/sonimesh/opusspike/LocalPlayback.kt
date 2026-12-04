package com.sonimesh.opusspike

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Process
import android.os.SystemClock
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Replays captured PCM on the phone.
 *
 * The stream is marked as not capturable, so the phone's own copy stays out of
 * playback capture instead of being captured and replayed again.
 */
internal class LocalPlayback
private constructor(
    private val track: AudioTrack,
    private val queue: LocalPlaybackQueue,
    private val onState: (LabPhoneAudio, String?) -> Unit,
) : AutoCloseable {
    private val active = AtomicBoolean(true)
    private val thread = Thread(::play, "audio-lab-local-playback")
    private var reported = false

    fun start() = thread.start()

    /** Copies one captured frame for the phone; ignored after [close]. */
    fun offer(pcm: ShortArray) {
        if (active.get()) queue.offer(pcm)
    }

    /** Frames the mixer has played; wraps after about 24 hours. */
    fun playedFrames(): Long = track.playbackHeadPosition.toLong() and 0xffff_ffffL

    private fun play() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
        try {
            track.play()
            while (active.get()) {
                val frame = queue.take(POLL_MILLIS) ?: continue
                try {
                    write(frame)
                } finally {
                    queue.release(frame)
                }
                if (!reported) {
                    reported = true
                    onState(LabPhoneAudio.Playing, null)
                }
            }
        } catch (error: Exception) {
            if (active.get()) onState(LabPhoneAudio.Unavailable, error.message ?: error.javaClass.simpleName)
        }
    }

    private fun write(frame: ShortArray) {
        var offset = 0
        while (offset < frame.size && active.get()) {
            val written = track.write(frame, offset, frame.size - offset, AudioTrack.WRITE_NON_BLOCKING)
            check(written >= 0) { "phone playback write returned $written" }
            offset += written
            if (offset < frame.size) SystemClock.sleep(WRITE_WAIT_MILLIS)
        }
    }

    override fun close() {
        if (!active.getAndSet(false)) return
        thread.interrupt()
        // The original audio resumes on the phone once capture ends, so the unplayed tail is dropped.
        runCatching { track.pause() }
        queue.clear()
        thread.join(CLOSE_TIMEOUT_MILLIS)
        runCatching { track.release() }
    }

    companion object {
        /** Frames of unpublished audio kept between capture and phone playback. */
        const val QUEUE_FRAMES = 5
        private const val POLL_MILLIS = 100L
        private const val WRITE_WAIT_MILLIS = 2L
        private const val CLOSE_TIMEOUT_MILLIS = 500L

        fun create(
            samplesPerFrame: Int,
            onState: (LabPhoneAudio, String?) -> Unit,
        ): LocalPlayback {
            val minimum = AudioTrack.getMinBufferSize(48_000, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
            check(minimum > 0) { "phone playback format is unavailable" }
            val track = AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .setAllowedCapturePolicy(AudioAttributes.ALLOW_CAPTURE_BY_NONE)
                        .build(),
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setSampleRate(48_000)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                        .build(),
                )
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setBufferSizeInBytes(maxOf(minimum, 3 * samplesPerFrame * 2 * 2))
                .build()
            return LocalPlayback(track, LocalPlaybackQueue(QUEUE_FRAMES, samplesPerFrame), onState)
        }
    }
}
