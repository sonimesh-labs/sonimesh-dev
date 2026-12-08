package com.sonimesh.sender.capture

import android.Manifest
import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.sonimesh.sender.R
import com.sonimesh.sender.MainActivity

class CaptureService : Service() {
    override fun attachBaseContext(base: android.content.Context) {
        super.attachBaseContext(com.sonimesh.sender.AppLanguage.wrap(base))
    }

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        createNotificationChannel()
        notificationBuilder?.apply {
            setContentTitle(getString(R.string.capture_notification_title))
            clearActions()
            addAction(0, getString(R.string.stop_capture), stopPendingIntent())
        }
        updateForegroundNotification()
    }
    private val mainHandler = Handler(Looper.getMainLooper())
    private val teardownGate = CaptureTeardownGate()
    private var notificationManager: NotificationManager? = null
    private var notificationBuilder: NotificationCompat.Builder? = null

    @Volatile
    private var audioRecord: AudioRecord? = null

    @Volatile
    private var mediaProjection: MediaProjection? = null

    @Volatile
    private var captureThread: Thread? = null

    private var projectionCallback: MediaProjection.Callback? = null

    @Volatile
    private var pendingOutcome: TerminalOutcome? = null

    @Volatile
    private var pendingCleanupFailureCount: Int = 0

    private val pendingFatalFailure = DeferredCaptureFatalFailure()

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            teardown(TerminalOutcome.Stopped(CaptureStopReason.UserRequested))
            return START_NOT_STICKY
        }
        when (captureStartAdmission(
            teardownStarted = teardownGate.isTeardownStarted(),
            ownsCaptureLifecycle = audioRecord != null ||
                mediaProjection != null ||
                captureThread != null,
        )) {
            CaptureStartAdmission.Start -> Unit
            CaptureStartAdmission.IgnoreActiveDuplicate -> return START_NOT_STICKY
            CaptureStartAdmission.RejectRetiringGeneration -> {
                CaptureStateStore.publishRetiringServiceStartFailure()
                return START_NOT_STICKY
            }
        }

        val resultCode = intent?.getIntExtra(EXTRA_RESULT_CODE, Activity.RESULT_CANCELED)
            ?: Activity.RESULT_CANCELED
        val resultData = intent?.projectionData()
        if (resultCode != Activity.RESULT_OK || resultData == null) {
            teardown(TerminalOutcome.Failed("Missing playback capture consent result"))
            return START_NOT_STICKY
        }

        val captureSource = CaptureSource.fromWireValue(
            intent?.getStringExtra(EXTRA_CAPTURE_SOURCE),
        )
        try {
            startForegroundServiceNotification()
            startCapture(resultCode, resultData, captureSource)
        } catch (error: SecurityException) {
            teardown(TerminalOutcome.Failed("Foreground capture service permission was rejected"))
        } catch (error: IllegalStateException) {
            teardown(TerminalOutcome.Failed("Foreground capture service could not start"))
        }
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        teardown(TerminalOutcome.Stopped(CaptureStopReason.ServiceDestroyed))
        notificationManager = null
        notificationBuilder = null
        super.onDestroy()
    }

    private fun startCapture(
        resultCode: Int,
        resultData: Intent,
        captureSource: CaptureSource,
    ) {
        var candidateRecord: AudioRecord? = null
        var deferredFailure: Throwable? = null

        fun requestTeardown(outcome: TerminalOutcome) {
            try {
                teardown(outcome)
            } catch (failure: Throwable) {
                deferredFailure = mergeCaptureFatalFailures(deferredFailure, failure)
            }
        }

        try {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO)
                != PackageManager.PERMISSION_GRANTED
            ) {
                throw CaptureSetupException("Microphone permission is not available")
            }
            val projectionManager = getSystemService(MediaProjectionManager::class.java)
            val projection = projectionManager.getMediaProjection(resultCode, resultData)
                ?: throw CaptureSetupException("MediaProjection could not be created")
            val callback = object : MediaProjection.Callback() {
                override fun onStop() {
                    teardown(TerminalOutcome.Stopped(CaptureStopReason.ProjectionRevoked))
                }
            }
            mediaProjection = projection
            projectionCallback = callback
            projection.registerCallback(callback, mainHandler)

            val setup = createAudioRecord(projection, captureSource)
            val record = setup.record.also { candidateRecord = it }
            if (record.state != AudioRecord.STATE_INITIALIZED) {
                throw CaptureSetupException("AudioRecord did not initialize")
            }

            val format = observedFormat(record, setup.minimumBufferBytes)
            audioRecord = record
            candidateRecord = null
            CaptureStateStore.evidence.begin(SystemClock.elapsedRealtime(), captureSource, format)

            record.startRecording()
            CaptureStateStore.publishCapturing(format)
            startCaptureThread(record, format)
        } catch (error: SecurityException) {
            requestTeardown(TerminalOutcome.Failed("Capture permission was rejected by the platform"))
        } catch (error: IllegalArgumentException) {
            requestTeardown(TerminalOutcome.Failed("Capture format was rejected by the platform"))
        } catch (error: IllegalStateException) {
            requestTeardown(TerminalOutcome.Failed("Capture could not start"))
        } catch (error: CaptureSetupException) {
            requestTeardown(TerminalOutcome.Failed(error.message ?: "Capture setup failed"))
        } catch (error: Throwable) {
            // Preserve an unexpected fatal setup failure while still taking the
            // normal teardown path before it can escape this method.
            deferredFailure = mergeCaptureFatalFailures(deferredFailure, error)
            requestTeardown(TerminalOutcome.Failed("Capture setup failed"))
        } finally {
            candidateRecord?.let { record ->
                val cleanup = collectCaptureCleanupFailures({ record.release() })
                if (cleanup.ordinaryFailureCount > 0) {
                    Log.e(
                        LOG_TAG,
                        "Capture setup cleanup completed with ${cleanup.ordinaryFailureCount} failed steps",
                    )
                }
                deferredFailure = mergeCaptureFatalFailures(
                    deferredFailure,
                    cleanup.fatalFailure,
                )
            }
        }
        deferredFailure?.let { throw it }
    }

    @android.annotation.SuppressLint("MissingPermission")
    private fun createAudioRecord(
        projection: MediaProjection,
        captureSource: CaptureSource,
    ): AudioRecordSetup {
        val captureConfigBuilder =
            android.media.AudioPlaybackCaptureConfiguration.Builder(projection)
        captureSource.usages.forEach(captureConfigBuilder::addMatchingUsage)
        val captureConfig = captureConfigBuilder.build()
        val minimumBuffer = AudioRecord.getMinBufferSize(
            REQUESTED_SAMPLE_RATE_HZ,
            AudioFormat.CHANNEL_IN_STEREO,
            AudioFormat.ENCODING_PCM_16BIT,
        )
        if (minimumBuffer <= 0) {
            throw CaptureSetupException("Platform returned an invalid AudioRecord buffer size")
        }
        if (minimumBuffer > MAX_CAPTURE_BUFFER_BYTES) {
            throw CaptureSetupException("AudioRecord minimum buffer exceeds the prototype bound")
        }
        val requestedBytes = REQUESTED_READ_SAMPLES * Short.SIZE_BYTES
        val bufferSize = maxOf(minimumBuffer, requestedBytes)

        val record = AudioRecord.Builder()
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(REQUESTED_SAMPLE_RATE_HZ)
                    .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
                    .build(),
            )
            .setBufferSizeInBytes(bufferSize)
            .setAudioPlaybackCaptureConfig(captureConfig)
            .build()
        return AudioRecordSetup(record, minimumBuffer)
    }

    private fun observedFormat(record: AudioRecord, minimumBufferBytes: Int): CaptureFormat {
        val bufferBytes = record.bufferSizeInFrames.toLong()
            .times(record.channelCount.toLong())
            .times(Short.SIZE_BYTES.toLong())
            .takeIf { it in 1..MAX_CAPTURE_BUFFER_BYTES.toLong() }
            ?.toInt()
            ?: throw CaptureSetupException("AudioRecord reported an unbounded buffer")
        return CaptureFormat.fromObserved(
            sampleRateHz = record.sampleRate,
            channels = record.channelCount,
            audioSource = record.audioSource,
            channelMask = record.channelConfiguration,
            bufferSizeBytes = bufferBytes,
            minimumBufferBytes = minimumBufferBytes,
        ) ?: throw CaptureSetupException("AudioRecord reported an unsupported format")
    }

    private fun startCaptureThread(record: AudioRecord, format: CaptureFormat) {
        val thread = Thread({ readCaptureLoop(record, format) }, "sonimesh-capture")
        captureThread = thread
        if (!teardownGate.launchReader(thread::start)) {
            captureThread = null
        }
    }

    private fun readCaptureLoop(record: AudioRecord, format: CaptureFormat) {
        val buffer = ShortArray(MAX_READ_SAMPLES)
        val signalMonitor = CaptureSignalMonitor(
            silentFrameThreshold = format.sampleRateHz.toLong() * NO_SIGNAL_DURATION_MS / 1_000,
        )
        val evidenceThrottle = CaptureEvidencePublishThrottle(
            CAPTURE_EVIDENCE_PUBLISH_INTERVAL_MS,
        )
        val readProgress = CaptureReadProgress(CAPTURE_READ_TIMEOUT_MS)

        try {
            while (!teardownGate.isTeardownStarted()) {
                if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO)
                    != PackageManager.PERMISSION_GRANTED
                ) {
                    mainHandler.post {
                        if (!teardownGate.isTeardownStarted()) {
                            teardown(TerminalOutcome.Failed("Microphone permission was revoked"))
                        }
                    }
                    return
                }

                val read = try {
                    // Non-blocking reads keep teardown independent of platform read wake-up behavior.
                    readCaptureSamples(
                        evidence = CaptureStateStore.evidence,
                        shouldRecordFailure = { !teardownGate.isTeardownStarted() },
                    ) {
                        record.read(buffer, 0, format.readSamples, AudioRecord.READ_NON_BLOCKING)
                    }
                } catch (error: SecurityException) {
                    if (!teardownGate.isTeardownStarted()) {
                        mainHandler.post {
                            if (!teardownGate.isTeardownStarted()) {
                                teardown(TerminalOutcome.Failed("Microphone permission was revoked"))
                            }
                        }
                    }
                    return
                } catch (error: RuntimeException) {
                    if (!teardownGate.isTeardownStarted()) {
                        mainHandler.post {
                            if (!teardownGate.isTeardownStarted()) {
                                teardown(TerminalOutcome.Failed("AudioRecord read failed"))
                            }
                        }
                    }
                    return
                }
                val readCompletedAtMillis = SystemClock.elapsedRealtime()
                if (read == 0) {
                    if (readProgress.stalled(empty = true, nowMillis = readCompletedAtMillis)) {
                        mainHandler.post {
                            if (!teardownGate.isTeardownStarted()) {
                                teardown(TerminalOutcome.Failed("Audio capture stopped producing samples. Start a new capture and try again."))
                            }
                        }
                        return
                    }
                    try {
                        Thread.sleep(CAPTURE_POLL_INTERVAL_MS)
                    } catch (error: InterruptedException) {
                        if (!teardownGate.isTeardownStarted()) {
                            mainHandler.post {
                                if (!teardownGate.isTeardownStarted()) {
                                    teardown(TerminalOutcome.Failed("AudioRecord reader was interrupted"))
                                }
                            }
                        }
                        return
                    }
                    continue
                }
                if (read < 0) {
                    if (teardownGate.isTeardownStarted()) {
                        return
                    }
                    CaptureStateStore.evidence.recordReadError()
                    mainHandler.post {
                        if (!teardownGate.isTeardownStarted()) {
                            teardown(TerminalOutcome.Failed("AudioRecord read failed"))
                        }
                    }
                    return
                }
                if (teardownGate.isTeardownStarted()) {
                    return
                }

                val framesRead = completedCaptureFrames(
                    samplesRead = read,
                    requestedSamples = format.readSamples,
                    channels = format.channels,
                )
                if (framesRead == null) {
                    CaptureStateStore.evidence.recordReadError()
                    mainHandler.post {
                        if (!teardownGate.isTeardownStarted()) {
                            teardown(TerminalOutcome.Failed("AudioRecord returned an invalid read size"))
                        }
                    }
                    return
                }
                readProgress.stalled(empty = false, nowMillis = readCompletedAtMillis)

                val peakMagnitude = capturePeakMagnitude(buffer, read)
                val silent = peakMagnitude == 0
                CaptureStateStore.evidence.recordRead(
                    frames = framesRead,
                    silent = silent,
                    completedAtMillis = readCompletedAtMillis,
                    peakMagnitude = peakMagnitude,
                )
                if (evidenceThrottle.shouldPublish(readCompletedAtMillis)) {
                    mainHandler.post {
                        if (!teardownGate.isTeardownStarted()) {
                            CaptureStateStore.publishEvidence()
                            updateForegroundNotification()
                        }
                    }
                }
                when (signalMonitor.observe(silent, framesRead)) {
                    CaptureSignalTransition.NoCapturableAudio -> {
                        mainHandler.post {
                            if (!teardownGate.isTeardownStarted()) {
                                CaptureStateStore.publishNoCapturableAudio(format)
                                updateForegroundNotification()
                            }
                        }
                    }
                    CaptureSignalTransition.SignalDetected -> {
                        mainHandler.post {
                            if (!teardownGate.isTeardownStarted()) {
                                CaptureStateStore.publishCapturing(format)
                                updateForegroundNotification()
                            }
                        }
                    }
                    null -> Unit
                }
            }
        } catch (_: Exception) {
            // Unexpected ordinary reader exceptions still retire the capture
            // generation without being escalated as fatal JVM failures.
            teardown(TerminalOutcome.Failed("Capture reader failed"))
        } catch (failure: Throwable) {
            // A fatal reader failure must still take the one teardown path. The
            // gate keeps final release behind reader exit; finishTeardownIfReady
            // rethrows the retained failure after all bounded cleanup steps.
            teardown(TerminalOutcome.Failed("Capture reader failed"), failure)
        } finally {
            teardownGate.markReaderExited()
            mainHandler.post { finishTeardownIfReady() }
        }
    }

    private fun startForegroundServiceNotification() {
        val builder = NotificationCompat.Builder(this, NOTIFICATION_CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_btn_speak_now)
            .setContentTitle(getString(R.string.capture_notification_title))
            .setContentText(getString(R.string.capture_notification_checking))
            .setSubText(getString(R.string.capture_notification_duration, 0))
            .setContentIntent(openActivityPendingIntent())
            .setOngoing(true)
            .addAction(
                NotificationCompat.Action.Builder(
                    android.R.drawable.ic_menu_close_clear_cancel,
                    getString(R.string.stop_capture),
                    stopPendingIntent(),
                ).build(),
            )
        notificationManager = getSystemService(NotificationManager::class.java)
        notificationBuilder = builder
        ServiceCompat.startForeground(
            this,
            NOTIFICATION_ID,
            builder.build(),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
        )
    }

    private fun updateForegroundNotification() {
        val builder = notificationBuilder ?: return
        val manager = notificationManager ?: return
        val state = CaptureStateStore.state.value
        val text = when (state.status) {
            is CaptureStatus.NoCapturableAudio -> R.string.capture_notification_no_signal
            is CaptureStatus.Capturing -> if (state.evidence.capturedFrames > state.evidence.silentFrames) {
                R.string.capture_notification_signal
            } else {
                R.string.capture_notification_checking
            }
            else -> return
        }
        val seconds = state.evidence.captureDurationMillis / 1_000
        builder.setContentText(getString(text))
        builder.setSubText(getString(R.string.capture_notification_duration, seconds))
        manager.notify(NOTIFICATION_ID, builder.build())
    }

    private fun openActivityPendingIntent(): PendingIntent = PendingIntent.getActivity(
        this,
        OPEN_ACTIVITY_REQUEST_CODE,
        Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        },
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    private fun stopPendingIntent(): PendingIntent = PendingIntent.getService(
        this,
        STOP_REQUEST_CODE,
        Intent(this, CaptureService::class.java).setAction(ACTION_STOP),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    private fun createNotificationChannel() {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(
                NOTIFICATION_CHANNEL_ID,
                getString(R.string.capture_channel_name),
                NotificationManager.IMPORTANCE_LOW,
            ),
        )
    }

    private fun teardown(outcome: TerminalOutcome, fatalFailure: Throwable? = null) {
        pendingFatalFailure.retain(fatalFailure)
        if (teardownGate.beginTeardown()) {
            pendingOutcome = outcome
            val stopRequests = collectCaptureCleanupFailures(
                { captureThread?.interrupt() },
                { audioRecord?.stop() },
            )
            pendingCleanupFailureCount = stopRequests.ordinaryFailureCount
            pendingFatalFailure.retain(stopRequests.fatalFailure)
            teardownGate.markOutcomeReady()
        }
        finishTeardownIfReady()
    }

    private fun finishTeardownIfReady() {
        val outcome = pendingOutcome ?: return
        if (!teardownGate.claimFinish()) {
            return
        }
        val record = audioRecord
        val projection = mediaProjection
        val callback = projectionCallback
        captureThread = null
        audioRecord = null
        mediaProjection = null
        projectionCallback = null
        pendingOutcome = null

        val finalCleanup = collectCaptureCleanupFailures(
            { record?.release() },
            {
                if (projection != null && callback != null) {
                    projection.unregisterCallback(callback)
                }
            },
            { projection?.stop() },
            {
                when (outcome) {
                    is TerminalOutcome.Stopped -> CaptureStateStore.publishStopped(outcome.reason)
                    is TerminalOutcome.Failed -> CaptureStateStore.publishFailure(outcome.message)
                }
            },
            { ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE) },
            { stopSelf() },
        )
        val failedCleanupSteps = pendingCleanupFailureCount + finalCleanup.ordinaryFailureCount
        val pendingFatal = pendingFatalFailure.take()
        pendingCleanupFailureCount = 0
        if (failedCleanupSteps > 0) {
            Log.e(LOG_TAG, "Capture cleanup completed with $failedCleanupSteps failed steps")
        }
        mergeCaptureFatalFailures(pendingFatal, finalCleanup.fatalFailure)?.let { throw it }
    }

    private sealed interface TerminalOutcome {
        data class Stopped(val reason: CaptureStopReason) : TerminalOutcome
        data class Failed(val message: String) : TerminalOutcome
    }

    private data class AudioRecordSetup(
        val record: AudioRecord,
        val minimumBufferBytes: Int,
    )

    private class CaptureSetupException(message: String) : Exception(message)

    private fun Intent.projectionData(): Intent? {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            getParcelableExtra(EXTRA_RESULT_DATA, Intent::class.java)
        } else {
            @Suppress("DEPRECATION")
            getParcelableExtra(EXTRA_RESULT_DATA)
        }
    }

    companion object {
        const val ACTION_STOP = "com.sonimesh.sender.action.STOP_CAPTURE"
        const val EXTRA_RESULT_CODE = "com.sonimesh.sender.extra.RESULT_CODE"
        const val EXTRA_RESULT_DATA = "com.sonimesh.sender.extra.RESULT_DATA"
        const val EXTRA_CAPTURE_SOURCE = "com.sonimesh.sender.extra.CAPTURE_SOURCE"

        private const val LOG_TAG = "SoniMeshCapture"
        private const val NOTIFICATION_CHANNEL_ID = "sonimesh-capture"
        private const val NOTIFICATION_ID = 1001
        private const val STOP_REQUEST_CODE = 1002
        private const val OPEN_ACTIVITY_REQUEST_CODE = 1003
        private const val NO_SIGNAL_DURATION_MS = 2_000L
        private const val CAPTURE_POLL_INTERVAL_MS = 5L
        private const val CAPTURE_READ_TIMEOUT_MS = 5_000L
        private const val CAPTURE_EVIDENCE_PUBLISH_INTERVAL_MS = 500L
        private const val REQUESTED_SAMPLE_RATE_HZ = 48_000
        private const val REQUESTED_CHANNELS = 2
        private const val REQUESTED_READ_FRAMES = 960
        private const val REQUESTED_READ_SAMPLES = REQUESTED_READ_FRAMES * REQUESTED_CHANNELS
    }
}
