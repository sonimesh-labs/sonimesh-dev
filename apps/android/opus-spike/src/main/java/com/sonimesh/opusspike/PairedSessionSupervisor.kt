package com.sonimesh.opusspike

import com.sonimesh.sender.pairing.PairedConnection
import com.sonimesh.sender.pairing.PairingClient
import com.sonimesh.sender.pairing.StreamControlResult
import com.sonimesh.sender.pairing.StreamIdentity
import com.sonimesh.sender.pairing.StreamParameters
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.SocketTimeoutException
import java.security.SecureRandom
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import android.os.SystemClock
import android.util.Log
import java.util.concurrent.atomic.AtomicInteger

internal data class EncodedPacket(val sequence: Long, val bytes: ByteArray)

internal class PairedSessionSupervisor(
    private val running: AtomicBoolean,
    private val producerFinished: AtomicBoolean,
    private val packets: ArrayBlockingQueue<EncodedPacket>,
    private val invitation: ByteArray,
    private val destination: Inet4Address,
    private val destinationPort: Int,
    private val setupSocket: SetupSocket,
    private val onStatus: (String) -> Unit,
    private val onInitialSessionStarted: () -> Unit,
    private val onReconnectFailure: (String) -> Unit,
    private val onPacketSent: () -> Unit,
) : Thread("audio-lab-paired-session") {
    private val traceId = nextTraceId.incrementAndGet()
    private val startupComplete = CountDownLatch(1)

    @Volatile
    private var startupError: Exception? = null

    @Volatile
    private var hasStartedSession = false

    @Volatile
    private var activeSocket: java.net.Socket? = null

    @Volatile
    var stopResult: Result<StreamControlResult>? = null
        private set

    @Volatile
    var senderDrainFailed = false
        private set

    fun awaitStarted() {
        startupComplete.await()
        startupError?.let { throw it }
    }

    fun cancel() {
        val socket = activeSocket
        if (socket == null) {
            interrupt()
            return
        }
        Thread({
            try {
                Thread.sleep(STOP_SOCKET_CLOSE_GRACE_MS)
                if (isAlive && !running.get()) runCatching { socket.close() }
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
            }
        }, "audio-lab-control-cancel").apply {
            isDaemon = true
            start()
        }
    }

    override fun run() {
        val reconnectFailures = PairedReconnectFailures()
        try {
            while (running.get()) {
                val isReconnectAttempt = hasStartedSession
                if (isReconnectAttempt) {
                    onStatus("Desktop connection lost. Reconnecting while capture continues…")
                    if (!waitBeforeReconnect(reconnectFailures.count)) break
                }

                var sessionEstablishedAt: Long? = null
                var sessionEndedAt: Long? = null
                try {
                    runSession(
                        onEstablished = { sessionEstablishedAt = SystemClock.elapsedRealtime() },
                        onEnded = { sessionEndedAt = SystemClock.elapsedRealtime() },
                    )
                } catch (error: Exception) {
                    Log.i(TAG, "paired[$traceId] session ended (${error.javaClass.simpleName})")
                    if (!hasStartedSession) {
                        startupError = error
                        return
                    }
                    if (!running.get()) {
                        if (stopResult == null) {
                            stopResult = Result.failure(IOException("control connection closed before the desktop confirmed stop"))
                        }
                        break
                    }
                    reconnectFailures.sessionEnded(
                        isReconnectAttempt,
                        sessionEstablishedAt,
                        sessionEndedAt ?: SystemClock.elapsedRealtime(),
                    )
                    if (reconnectFailures.count >= MAX_RECONNECT_ATTEMPTS) {
                        onReconnectFailure("Desktop connection could not stay connected after $MAX_RECONNECT_ATTEMPTS attempts. Stop and start capture to try again.")
                        break
                    }
                }
            }
        } finally {
            if (!hasStartedSession && startupError == null && running.get()) {
                startupError = IOException("paired session ended before startup completed")
            }
            startupComplete.countDown()
            invitation.fill(0)
        }
    }

    private fun runSession(onEstablished: () -> Unit, onEnded: () -> Unit) {
        val connection = connect()
        activeSocket = connection.socket
        if (!running.get()) {
            activeSocket = null
            connection.close()
            return
        }
        var identity: StreamIdentity? = null
        val sessionActive = AtomicBoolean(true)
        var sender: Thread? = null
        try {
            Log.i(
                TAG,
                "paired[$traceId] control connected local=${connection.socket.localSocketAddress} remote=${connection.socket.remoteSocketAddress}",
            )
            connection.negotiateHello("android audio lab", listOf(2))
            Log.i(TAG, "paired[$traceId] hello complete")
            val session = nextSessionId()
            val streamIdentity = StreamIdentity(session, 1, 0)
            identity = streamIdentity
            Log.i(TAG, "paired[$traceId] StreamStart identity session=${session.toULong().toString(16)} stream=${streamIdentity.streamId}")
            var startAttempt = 0
            requirePairedStart(
                startPairedWithRetry(
                    running::get,
                    Thread::sleep,
                    onRetry = { Log.i(TAG, "paired[$traceId] retrying StreamStart") },
                ) {
                    startAttempt += 1
                    val result = connection.startStream(StreamParameters(streamIdentity, 48_000, 2, 20))
                    when (result) {
                        is StreamControlResult.Rejected -> Log.i(
                            TAG,
                            "paired[$traceId] StreamStart[$startAttempt] rejected code=${result.code} retryable=${result.retryable} reason=${rejectionReason(result.detail)}",
                        )
                        is StreamControlResult.Status -> Log.i(
                            TAG,
                            "paired[$traceId] StreamStart[$startAttempt] status=${result.state}",
                        )
                    }
                    result
                },
            )
            check(setupSocket.handoff()) { "capture stopped while starting stream" }
            check(running.get()) { "capture stopped while starting stream" }

            val sealer = LabMediaSealer(connection.mediaRoot, session, 1, 0)
            packets.clear()
            sender = Thread({
                sendMedia(sessionActive, sealer)
            }, "audio-lab-paired-sender").also { it.start() }
            connection.socket.soTimeout = CONTROL_POLL_TIMEOUT_MS
            onEstablished()
            if (hasStartedSession) {
                onStatus("Desktop connection restored. Sending captured audio again.")
            } else {
                hasStartedSession = true
                onInitialSessionStarted()
                startupComplete.countDown()
            }
            Log.i(TAG, "paired[$traceId] media session started")

            while (running.get() && sessionActive.get()) {
                try {
                    when (connection.socket.inputStream.read()) {
                        -1 -> throw IOException("desktop closed the control connection")
                        else -> throw IOException("unexpected desktop control data")
                    }
                } catch (_: SocketTimeoutException) {
                    // The control channel has no messages while capture is running.
                }
            }

            if (running.get()) throw IOException("paired media sender ended")

            if (!running.get()) {
                val drain = drainPairedSender(sender, sessionActive, SENDER_DRAIN_TIMEOUT_MS, SENDER_EXIT_TIMEOUT_MS)
                senderDrainFailed = drain != SenderDrainResult.Complete
                stopResult = if (drain == SenderDrainResult.StillRunning) {
                    Result.failure(IOException("media sender did not stop before the desktop stop request"))
                } else {
                    attemptPairedStop(identity, false) { stream ->
                        connection.stopStream(stream, 2_000)
                    }
                }
            }
        } finally {
            onEnded()
            sessionActive.set(false)
            sender?.join(SENDER_EXIT_TIMEOUT_MS)
            if (sender?.isAlive == true) sender?.interrupt()
            if (activeSocket === connection.socket) activeSocket = null
            connection.close()
        }
    }

    private fun connect(): PairedConnection {
        var connectAttempt = 0
        val connection = connectPairedWithRetry(running::get, Thread::sleep, onRetry = {
            Log.i(TAG, "paired[$traceId] retrying control connection")
            if (!hasStartedSession) onStatus("Desktop listener is not ready. Retrying connection…")
        }) {
            connectAttempt += 1
            Log.i(TAG, "paired[$traceId] control connection attempt $connectAttempt")
            val raw = java.net.Socket()
            check(setupSocket.track(raw)) { "capture stopped before pairing" }
            PairingClient.connect(invitation, raw, CONNECT_TIMEOUT_MS).also {
                Log.i(TAG, "paired[$traceId] connected remote=${it.socket.remoteSocketAddress}")
            }
        }
        try {
            check(running.get()) { "capture stopped during pairing" }
            return connection
        } catch (error: Exception) {
            connection.close()
            throw error
        }
    }

    private fun sendMedia(sessionActive: AtomicBoolean, sealer: LabMediaSealer) {
        try {
            DatagramSocket().use { udp ->
                udp.connect(destination, destinationPort)
                var previousSendNanos: Long? = null
                val sequence = PairedMediaSequence()
                while (sessionActive.get() && (!producerFinished.get() || packets.isNotEmpty())) {
                    val packet = takePacedPacket(packets) {
                        waitForPairedSendGap(previousSendNanos, sessionActive::get, SystemClock::elapsedRealtimeNanos, TimeUnit.NANOSECONDS::sleep)
                    } ?: if (!sessionActive.get() || Thread.currentThread().isInterrupted) break else continue
                    if (!sessionActive.get()) break
                    val sessionSequence = sequence.next(packet.sequence)
                    val datagram = sealer.seal(sessionSequence, sessionSequence * 960, 0, packet.bytes)
                    udp.send(DatagramPacket(datagram, datagram.size))
                    previousSendNanos = SystemClock.elapsedRealtimeNanos()
                    onPacketSent()
                }
            }
        } catch (error: Exception) {
            Log.e(TAG, "paired[$traceId] media sender failed", error)
            sessionActive.set(false)
        } finally {
            sealer.clear()
        }
    }

    private fun waitBeforeReconnect(failures: Int): Boolean {
        return waitForPairedReconnect(
            pairedReconnectDelayMillis(failures),
            running::get,
            SystemClock::elapsedRealtime,
            Thread::sleep,
        )
    }

    private fun nextSessionId(): Long {
        val random = SecureRandom()
        var session = random.nextLong()
        while (session == 0L) session = random.nextLong()
        return session
    }

    private companion object {
        const val TAG = "SoniMeshLab"
        val nextTraceId = AtomicInteger()
        const val MAX_RECONNECT_ATTEMPTS = 12
        const val MAX_RECONNECT_DELAY_MS = 4_000L
        const val CONTROL_POLL_TIMEOUT_MS = 250
        const val CONNECT_TIMEOUT_MS = 3_000
        const val SENDER_DRAIN_TIMEOUT_MS = 2_500L
        const val SENDER_EXIT_TIMEOUT_MS = 500L
        const val STOP_SOCKET_CLOSE_GRACE_MS = 6_000L
    }

    private fun rejectionReason(detail: String): String = when (detail) {
        "test-injected receiver unavailable" -> "test-injected"
        "output unavailable" -> "output-unavailable"
        else -> "other"
    }
}

/** Maps the continuous encoder sequence to a fresh paired media session. */
internal class PairedMediaSequence {
    private var first: Long? = null
    private var previous: Long? = null

    fun next(encodedSequence: Long): Long {
        require(encodedSequence >= 0 && (previous == null || encodedSequence > previous!!))
        val base = first ?: encodedSequence.also { first = it }
        val relative = encodedSequence - base
        require(relative <= 0xffff_ffffL)
        previous = encodedSequence
        return relative
    }
}

internal enum class SenderDrainResult { Complete, Incomplete, StillRunning }

internal fun drainPairedSender(
    sender: Thread?,
    sessionActive: AtomicBoolean,
    timeoutMillis: Long,
    exitTimeoutMillis: Long,
): SenderDrainResult {
    if (sender == null) return SenderDrainResult.Incomplete
    sender.join(timeoutMillis)
    if (sender.isAlive || !sessionActive.get()) {
        sessionActive.set(false)
        sender.interrupt()
        sender.join(exitTimeoutMillis)
        return if (sender.isAlive) SenderDrainResult.StillRunning else SenderDrainResult.Incomplete
    }
    return SenderDrainResult.Complete
}

internal fun pairedReconnectDelayMillis(failures: Int): Long =
    minOf(500L shl failures.coerceIn(0, 3), 4_000L)

internal fun <T> takePacedPacket(queue: ArrayBlockingQueue<T>, waitForGap: () -> Boolean): T? {
    if (!waitForGap()) return null
    return queue.poll(20, TimeUnit.MILLISECONDS)
}

internal fun waitForPairedSendGap(
    previousSendNanos: Long?,
    active: () -> Boolean,
    now: () -> Long,
    sleep: (Long) -> Unit,
): Boolean {
    while (active()) {
        if (previousSendNanos == null) return true
        val remaining = 10_000_000L - (now() - previousSendNanos)
        if (remaining <= 0) return true
        try {
            sleep(remaining)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            return false
        }
    }
    return false
}

internal fun waitForPairedReconnect(
    delay: Long,
    running: () -> Boolean,
    now: () -> Long,
    sleep: (Long) -> Unit,
): Boolean {
    val start = now()
    while (running()) {
        val remaining = delay - (now() - start)
        if (remaining <= 0) return running()
        try {
            sleep(minOf(100L, remaining))
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            return false
        }
    }
    return false
}

internal class PairedReconnectFailures {
    var count = 0
        private set

    fun sessionEnded(isReconnectAttempt: Boolean, establishedAt: Long?, now: Long) {
        if (!isReconnectAttempt) return
        count = if (establishedAt != null && now - establishedAt >= 10_000L) 0 else count + 1
    }
}
