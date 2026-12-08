package com.sonimesh.sender

import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.res.stringResource
import com.sonimesh.sender.R
import com.sonimesh.sender.capture.CaptureEvidenceSnapshot
import com.sonimesh.sender.capture.CaptureSource
import com.sonimesh.sender.capture.CaptureStatus
import com.sonimesh.sender.capture.CaptureUiState
import com.sonimesh.sender.capture.isActive
import com.sonimesh.sender.capture.isAwaitingAuthorization
import java.util.Locale

private val CardShape = RoundedCornerShape(22.dp)
private val TileShape = RoundedCornerShape(15.dp)
private val StatusSurface = Color(0xFF11171C)
private val StatusText = Color(0xFFF5F8F7)
private val StatusMutedText = Color(0xFFB1BCBE)

@Composable
internal fun CaptureScreen(
    state: CaptureUiState,
    selectedSource: CaptureSource,
    onSourceSelected: (CaptureSource) -> Unit,
    onStart: () -> Unit,
    onStop: () -> Unit,
    onCopyEvidence: () -> Unit,
    onShareEvidence: () -> Unit,
    testTonePlaying: Boolean,
    onToggleTestTone: () -> Unit,
    usageCheckRunning: Boolean,
    usageCheckSummary: String,
    onRunUsageCheck: () -> Unit,
    onLanguage: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .statusBarsPadding()
            .verticalScroll(rememberScrollState())
            .navigationBarsPadding()
            .padding(horizontal = 20.dp, vertical = 24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        CaptureHeader()
        OutlinedButton(onClick = onLanguage) { Text(stringResource(R.string.language)) }
        CaptureStatusCard(status = state.status, evidence = state.evidence)
        CaptureActionCard(
            active = state.status.isActive(),
            starting = state.status.isAwaitingAuthorization(),
            selectedSource = selectedSource,
            onSourceSelected = onSourceSelected,
            onStart = onStart,
            onStop = onStop,
            testTonePlaying = testTonePlaying,
            onToggleTestTone = onToggleTestTone,
            usageCheckRunning = usageCheckRunning,
            usageCheckSummary = usageCheckSummary,
            onRunUsageCheck = onRunUsageCheck,
        )
        CaptureSummaryCard(status = state.status, evidence = state.evidence)
        if (state.evidence.hasObservations()) {
            CaptureEvidenceCard(
                evidence = state.evidence,
                onCopyEvidence = onCopyEvidence,
                onShareEvidence = onShareEvidence,
            )
        }
        CaptureBoundaryCard()
    }
}

@Composable
private fun CaptureHeader() {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            BrandMark()
            Text(
                "SoniMesh",
                color = MaterialTheme.colorScheme.onSurface,
                fontWeight = FontWeight.Bold,
                style = MaterialTheme.typography.titleMedium,
            )
        }
        Text(
            stringResource(R.string.text_capture_phone_audio_fd696),
            color = MaterialTheme.colorScheme.onSurface,
            fontWeight = FontWeight.SemiBold,
            style = MaterialTheme.typography.headlineMedium,
        )
        Text(
            stringResource(R.string.text_private_on_device_control_for_bounded_playback_789f9),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

@Composable
private fun BrandMark() {
    Box(
        modifier = Modifier
            .size(30.dp)
            .clip(RoundedCornerShape(9.dp))
            .background(MaterialTheme.colorScheme.primary),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            horizontalArrangement = Arrangement.spacedBy(2.5.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            listOf(6.dp, 12.dp, 8.dp, 14.dp).forEach { barHeight ->
                Box(
                    modifier = Modifier
                        .width(2.5.dp)
                        .height(barHeight)
                        .clip(RoundedCornerShape(2.dp))
                        .background(MaterialTheme.colorScheme.onPrimary),
                )
            }
        }
    }
}

@Composable
private fun CaptureStatusCard(status: CaptureStatus, evidence: CaptureEvidenceSnapshot) {
    val palette = status.palette()
    Card(
        modifier = Modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite },
        colors = CardDefaults.cardColors(containerColor = StatusSurface),
        shape = CardShape,
    ) {
        Column(
            modifier = Modifier.padding(22.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                StatusPill(text = status.label(), palette = palette)
                if (status is CaptureStatus.Capturing) {
                    BreathingStatusIndicator(color = palette.indicator)
                } else {
                    StatusIndicator(color = palette.indicator)
                }
            }
            Text(
                text = status.headline(),
                color = StatusText,
                fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.headlineSmall,
            )
            Text(
                text = status.localizedDescription(),
                color = StatusMutedText,
                style = MaterialTheme.typography.bodyMedium,
            )
            RecentPeakLevel(status = status, evidence = evidence)
        }
    }
}

@Composable
private fun RecentPeakLevel(status: CaptureStatus, evidence: CaptureEvidenceSnapshot) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val localizedPeak = { value: Int -> context.localizedPeak(value) }
    val magnitude = evidence.recentPeakSampleMagnitude?.takeIf { status.isActive() }?.coerceIn(0, 32_768)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.capture_signal_peak),
                color = StatusMutedText,
                style = MaterialTheme.typography.labelMedium,
            )
            Text(
                text = magnitude?.let(localizedPeak)
                    ?: stringResource(R.string.capture_evidence_unavailable),
                color = StatusText,
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
            )
        }
        LinearProgressIndicator(
            progress = (magnitude ?: 0) / 32_768f,
            modifier = Modifier
                .fillMaxWidth()
                .height(6.dp),
            color = MaterialTheme.colorScheme.primary,
            trackColor = StatusText.copy(alpha = 0.16f),
        )
    }
}

@Composable
private fun CaptureSummaryCard(
    status: CaptureStatus,
    evidence: CaptureEvidenceSnapshot,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        shape = CardShape,
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SectionHeader(
                eyebrow = stringResource(R.string.text_session_c1085),
                title = stringResource(R.string.text_session_signal_b9cb8),
                supporting = stringResource(R.string.text_a_compact_readout_of_the_current_capture_ebf40),
            )
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SummaryMetric(
                    modifier = Modifier.weight(1f),
                    label = stringResource(R.string.capture_state),
                    value = status.metricLabel(),
                )
                SummaryMetric(
                    modifier = Modifier.weight(1f),
                    label = stringResource(R.string.capture_signal),
                    value = localizedCaptureText(status.signalLabel(evidence)),
                )
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SummaryMetric(
                    modifier = Modifier.weight(1f),
                    label = stringResource(R.string.capture_duration),
                    value = displayDuration(evidence.captureDurationMillis),
                )
                SummaryMetric(
                    modifier = Modifier.weight(1f),
                    label = stringResource(R.string.text_read_errors_48d49),
                    value = formatCount(evidence.readErrors),
                )
            }
        }
    }
}

@Composable
private fun CaptureEvidenceCard(
    evidence: CaptureEvidenceSnapshot,
    onCopyEvidence: () -> Unit,
    onShareEvidence: () -> Unit,
) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val localizedPeak = { value: Int -> context.localizedPeak(value) }
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        shape = CardShape,
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SectionHeader(
                eyebrow = stringResource(R.string.text_evidence_c4418),
                title = stringResource(R.string.text_local_observations_49801),
                supporting = stringResource(R.string.text_capture_counters_stay_on_this_device_and_1cf6d),
            )
            evidence.captureFormat?.let { format ->
                EvidenceItem(stringResource(R.string.capture_evidence_format), format.localizedDescription())
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                EvidenceItem(stringResource(R.string.capture_frames), formatCount(evidence.capturedFrames), Modifier.weight(1f))
                EvidenceItem(stringResource(R.string.text_silent_frames_109f8), formatCount(evidence.silentFrames), Modifier.weight(1f))
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                EvidenceItem(stringResource(R.string.text_silent_reads_7d874), formatCount(evidence.silentReads), Modifier.weight(1f))
                EvidenceItem(stringResource(R.string.text_read_errors_48d49), formatCount(evidence.readErrors), Modifier.weight(1f))
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                EvidenceItem(
                    stringResource(R.string.text_requested_usage_37d90),
                    evidence.captureSource?.label() ?: stringResource(R.string.capture_evidence_unavailable),
                    Modifier.weight(1f),
                )
                EvidenceItem(
                    stringResource(R.string.text_latest_read_cb2a5),
                    evidence.lastReadCompletionOffsetMillis?.let { "+${displayDuration(it)}" } ?: stringResource(R.string.capture_evidence_unavailable),
                    Modifier.weight(1f),
                )
            }
            EvidenceItem(
                stringResource(R.string.capture_evidence_peak),
                evidence.peakSampleMagnitude?.let(localizedPeak) ?: stringResource(R.string.capture_evidence_unavailable),
                Modifier.fillMaxWidth(),
            )
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    modifier = Modifier
                        .weight(1f)
                        .heightIn(min = 50.dp),
                    onClick = onCopyEvidence,
                    shape = TileShape,
                ) {
                    Text(stringResource(R.string.copy_capture_evidence), fontWeight = FontWeight.SemiBold)
                }
                OutlinedButton(
                    modifier = Modifier
                        .weight(1f)
                        .heightIn(min = 50.dp),
                    onClick = onShareEvidence,
                    shape = TileShape,
                ) {
                    Text(stringResource(R.string.share_capture_evidence), fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

@Composable
private fun CaptureActionCard(
    active: Boolean,
    starting: Boolean,
    selectedSource: CaptureSource,
    onSourceSelected: (CaptureSource) -> Unit,
    onStart: () -> Unit,
    onStop: () -> Unit,
    testTonePlaying: Boolean,
    onToggleTestTone: () -> Unit,
    usageCheckRunning: Boolean,
    usageCheckSummary: String,
    onRunUsageCheck: () -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        shape = CardShape,
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SectionHeader(
                eyebrow = stringResource(R.string.text_control_50978),
                title = when {
                    active -> stringResource(R.string.text_capture_is_running_379d6)
                    starting -> stringResource(R.string.text_waiting_for_authorization_33fbb)
                    else -> stringResource(R.string.text_ready_to_start_7196e)
                },
                supporting = when {
                    active -> stringResource(R.string.text_stopping_ends_the_current_bounded_run_and_04280)
                    starting -> stringResource(R.string.text_complete_or_dismiss_the_system_permission_request_62534)
                    else -> stringResource(R.string.text_starting_asks_for_permission_and_a_fresh_db71d)
                },
            )
            if (active) {
                OutlinedButton(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 50.dp),
                    onClick = onStop,
                    shape = TileShape,
                    colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                ) {
                    Text(stringResource(R.string.stop_capture), fontWeight = FontWeight.SemiBold)
                }
                Text(
                    text = stringResource(R.string.capture_test_tone_hint),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
                OutlinedButton(
                    modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
                    onClick = onToggleTestTone,
                    shape = TileShape,
                ) {
                    Text(stringResource(if (testTonePlaying) R.string.capture_test_tone_stop else R.string.capture_test_tone_start))
                }
                OutlinedButton(
                    modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
                    onClick = onRunUsageCheck,
                    enabled = usageCheckRunning || !testTonePlaying,
                    shape = TileShape,
                ) {
                    Text(
                        stringResource(
                            if (usageCheckRunning) R.string.capture_usage_check_cancel
                            else R.string.capture_usage_check_start,
                        ),
                    )
                }
                Text(
                    text = stringResource(R.string.capture_usage_check_hint),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
                if (usageCheckSummary.isNotEmpty()) {
                    Text(
                        text = usageCheckSummary,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                CaptureSourceSelector(
                    enabled = false,
                    selectedSource = selectedSource,
                    onSourceSelected = onSourceSelected,
                )
            } else {
                CaptureSourceSelector(
                    enabled = !starting,
                    selectedSource = selectedSource,
                    onSourceSelected = onSourceSelected,
                )
                Button(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 50.dp),
                    enabled = !starting,
                    onClick = onStart,
                    shape = TileShape,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.primary,
                        contentColor = MaterialTheme.colorScheme.onPrimary,
                    ),
                ) {
                    Text(
                        if (starting) stringResource(R.string.text_waiting_for_system_consent_bd2c2) else stringResource(R.string.text_start_capture_8f8bb),
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }
    }
}

@Composable
private fun CaptureSourceSelector(
    enabled: Boolean,
    selectedSource: CaptureSource,
    onSourceSelected: (CaptureSource) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            text = stringResource(R.string.capture_source_label),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium,
        )
        CaptureSource.entries.chunked(2).forEach { sources ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                sources.forEach { source ->
                    OutlinedButton(
                        modifier = Modifier
                            .weight(1f)
                            .semantics { selected = source == selectedSource },
                        enabled = enabled,
                        onClick = { onSourceSelected(source) },
                        shape = TileShape,
                        colors = if (source == selectedSource) {
                            ButtonDefaults.outlinedButtonColors(
                                containerColor = MaterialTheme.colorScheme.primaryContainer,
                                contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                        } else {
                            ButtonDefaults.outlinedButtonColors()
                        },
                    ) {
                        Text(source.label())
                    }
                }
            }
        }
    }
}

@Composable
private fun CaptureBoundaryCard() {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        shape = CardShape,
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                stringResource(R.string.text_capture_only_boundary_dc831),
                color = MaterialTheme.colorScheme.onSurface,
                fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.titleSmall,
            )
            Text(
                stringResource(R.string.text_audio_samples_are_discarded_locally_this_screen_184d1),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

@Composable
private fun SectionHeader(
    eyebrow: String,
    title: String,
    supporting: String,
) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(
            text = eyebrow,
            color = MaterialTheme.colorScheme.primary,
            fontWeight = FontWeight.Bold,
            letterSpacing = 1.4.sp,
            style = MaterialTheme.typography.labelSmall,
        )
        Text(
            text = title,
            color = MaterialTheme.colorScheme.onSurface,
            fontWeight = FontWeight.SemiBold,
            style = MaterialTheme.typography.titleMedium,
        )
        Text(
            text = supporting,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@Composable
private fun SummaryMetric(
    modifier: Modifier,
    label: String,
    value: String,
) {
    Surface(
        modifier = modifier,
        shape = TileShape,
        color = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(label, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall)
            Text(value, color = MaterialTheme.colorScheme.onSurface, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium)
        }
    }
}

@Composable
private fun EvidenceItem(
    label: String,
    value: String,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier,
        shape = TileShape,
        color = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(label, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall)
            Text(value, color = MaterialTheme.colorScheme.onSurface, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium)
        }
    }
}

@Composable
private fun StatusPill(
    text: String,
    palette: StatusPalette,
) {
    Surface(
        color = palette.indicator.copy(alpha = 0.16f),
        shape = RoundedCornerShape(999.dp),
    ) {
        Text(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
            text = text,
            color = palette.indicator,
            fontWeight = FontWeight.Bold,
            letterSpacing = 1.2.sp,
            style = MaterialTheme.typography.labelSmall,
        )
    }
}

@Composable
private fun BreathingStatusIndicator(color: Color) {
    val transition = rememberInfiniteTransition(label = "capture-status")
    val scale = transition.animateFloat(
        initialValue = 1f,
        targetValue = 1.22f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 1_200),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "status-pulse",
    ).value

    Box(
        modifier = Modifier
            .width(14.dp)
            .height(14.dp)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .clip(CircleShape)
            .background(color),
    )
}

@Composable
private fun StatusIndicator(color: Color) {
    Box(
        modifier = Modifier
            .width(14.dp)
            .height(14.dp)
            .clip(CircleShape)
            .background(color),
    )
}

private data class StatusPalette(
    val indicator: Color,
)

@Composable
private fun CaptureStatus.palette(): StatusPalette = when (this) {
    CaptureStatus.Idle,
    CaptureStatus.AwaitingPermission,
    CaptureStatus.AwaitingNotificationPermission,
    CaptureStatus.AwaitingProjectionConsent,
    -> StatusPalette(indicator = Color(0xFFA5B1B5))
    is CaptureStatus.Capturing -> StatusPalette(indicator = Color(0xFF36C8B6))
    is CaptureStatus.NoCapturableAudio -> StatusPalette(indicator = Color(0xFFE6AE54))
    is CaptureStatus.Stopped, is CaptureStatus.Failed -> StatusPalette(indicator = Color(0xFFE66F7F))
}

@Composable
private fun CaptureStatus.label(): String = when (this) {
    CaptureStatus.Idle -> stringResource(R.string.text_ready_fc554)
    CaptureStatus.AwaitingPermission -> stringResource(R.string.text_permission_ffd7c)
    CaptureStatus.AwaitingNotificationPermission -> stringResource(R.string.text_notifications_a62a2)
    CaptureStatus.AwaitingProjectionConsent -> stringResource(R.string.text_consent_b6768)
    is CaptureStatus.Capturing -> stringResource(R.string.text_active_c7263)
    is CaptureStatus.NoCapturableAudio -> stringResource(R.string.text_no_signal_b1069)
    is CaptureStatus.Stopped -> stringResource(R.string.text_stopped_a59e3)
    is CaptureStatus.Failed -> stringResource(R.string.text_attention_2e344)
}

@Composable
private fun CaptureStatus.metricLabel(): String = label()

@Composable
private fun CaptureStatus.headline(): String = when (this) {
    CaptureStatus.Idle -> stringResource(R.string.text_ready_for_a_fresh_capture_session_87fe0)
    CaptureStatus.AwaitingPermission -> stringResource(R.string.text_waiting_for_microphone_permission_fd909)
    CaptureStatus.AwaitingNotificationPermission -> stringResource(R.string.text_waiting_for_notification_permission_8e12c)
    CaptureStatus.AwaitingProjectionConsent -> stringResource(R.string.text_waiting_for_screen_capture_consent_8ae0f)
    is CaptureStatus.Capturing -> stringResource(R.string.text_capture_is_active_c4bac)
    is CaptureStatus.NoCapturableAudio -> stringResource(R.string.capture_notification_no_signal)
    is CaptureStatus.Stopped -> stringResource(R.string.text_capture_has_stopped_e503b)
    is CaptureStatus.Failed -> stringResource(R.string.text_capture_needs_attention_3af58)
}

internal fun CaptureStatus.signalLabel(evidence: CaptureEvidenceSnapshot): String = when (this) {
    is CaptureStatus.Capturing -> if (evidence.capturedFrames > evidence.silentFrames) "Observed" else "Checking"
    is CaptureStatus.NoCapturableAudio -> "None"
    else -> "Waiting"
}

@Composable
private fun CaptureSource.label(): String = when (this) {
    CaptureSource.Media -> stringResource(R.string.capture_source_media)
    CaptureSource.Game -> stringResource(R.string.capture_source_game)
    CaptureSource.Unknown -> stringResource(R.string.capture_source_unknown)
    CaptureSource.AllSupported -> stringResource(R.string.capture_source_all_supported)
}

@Composable
private fun formatCount(value: Long): String = androidx.compose.ui.platform.LocalContext.current.localizedNumber(value)

@Composable
private fun displayDuration(value: Long): String = stringResource(R.string.seconds_value, androidx.compose.ui.platform.LocalContext.current.localizedNumber(value / 1000.0, 1))
