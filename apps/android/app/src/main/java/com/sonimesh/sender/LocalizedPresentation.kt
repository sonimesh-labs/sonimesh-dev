package com.sonimesh.sender

import android.content.Context
import android.content.res.Configuration
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import com.sonimesh.sender.capture.CaptureFormat
import com.sonimesh.sender.capture.CaptureStatus
import com.sonimesh.sender.capture.CaptureStopReason
import java.text.NumberFormat
import java.util.Locale

internal fun Context.localizedNumber(value: Number, fractionDigits: Int = 0): String =
    NumberFormat.getNumberInstance(resources.configuration.locales[0]).apply {
        minimumFractionDigits = fractionDigits
        maximumFractionDigits = fractionDigits
    }.format(value)

internal fun Context.localizedPeak(value: Int): String =
    NumberFormat.getPercentInstance(resources.configuration.locales[0]).apply {
        minimumFractionDigits = 3
        maximumFractionDigits = 3
    }.format(value / 32_768.0)

@Composable
internal fun localizedCaptureText(message: String): String = LocalContext.current.captureText(message)

@Composable
internal fun CaptureFormat.localizedDescription(): String {
    val context = LocalContext.current
    return stringResource(R.string.capture_format_display, context.localizedNumber(sampleRateHz), context.localizedNumber(channels), context.localizedNumber(bufferSizeBytes))
}

@Composable
internal fun CaptureStatus.localizedDescription(): String = when (this) {
    CaptureStatus.Idle -> stringResource(R.string.capture_ready_description)
    CaptureStatus.AwaitingPermission -> stringResource(R.string.capture_waiting_mic)
    CaptureStatus.AwaitingNotificationPermission -> stringResource(R.string.capture_waiting_notification)
    CaptureStatus.AwaitingProjectionConsent -> stringResource(R.string.capture_waiting_projection)
    is CaptureStatus.Capturing -> stringResource(R.string.capture_active_description, format.localizedDescription())
    is CaptureStatus.NoCapturableAudio -> stringResource(R.string.capture_silent_description, format.localizedDescription())
    is CaptureStatus.Stopped -> stringResource(R.string.capture_stopped_description, stringResource(when (reason) {
        CaptureStopReason.UserRequested -> R.string.capture_stop_user
        CaptureStopReason.ProjectionRevoked -> R.string.capture_stop_projection
        CaptureStopReason.ServiceDestroyed -> R.string.capture_stop_service
    }))
    is CaptureStatus.Failed -> stringResource(R.string.capture_failed_description, LocalContext.current.captureError(message))
}

// Keep saved summaries and evidence independent of the current display language.
internal fun Context.englishString(id: Int, vararg args: Any): String =
    createConfigurationContext(Configuration(resources.configuration).apply { setLocale(Locale.ENGLISH) })
        .getString(id, *args)

internal fun Context.localizedUsageSummary(message: String): String {
    val sourceNames = mapOf("Media" to R.string.capture_source_media, "Game" to R.string.capture_source_game, "Other" to R.string.capture_source_unknown,
        "media" to R.string.capture_source_media, "game" to R.string.capture_source_game, "unknown" to R.string.capture_source_unknown)
    if (!message.startsWith("Usage check: ")) return captureText(message)
    val results = message.removePrefix("Usage check: ").split("; ").map { result ->
        val source = result.substringBefore(": ")
        val label = sourceNames[source]?.let { getString(it) } ?: source
        val id = when (result.substringAfter(": ")) {
            "signal observed" -> R.string.capture_usage_check_detected
            "no signal detected" -> R.string.capture_usage_check_not_detected
            "test tone unavailable" -> R.string.capture_usage_check_tone_unavailable
            else -> return@map result
        }
        getString(id, label)
    }
    return getString(R.string.capture_usage_check_summary, results.joinToString("; "))
}
