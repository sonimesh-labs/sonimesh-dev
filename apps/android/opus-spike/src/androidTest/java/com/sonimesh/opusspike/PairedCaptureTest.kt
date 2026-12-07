package com.sonimesh.opusspike

import android.app.Activity
import android.app.ActivityManager
import android.app.Notification
import android.app.NotificationManager
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.os.Bundle
import android.os.PowerManager
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.EditText
import android.widget.Spinner
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

internal fun deliverScannerResult(activity: LabActivity, requestCode: Int, resultCode: Int, contents: String?) {
    val callback = LabActivity::class.java.getDeclaredMethod(
        "onActivityResult", Int::class.javaPrimitiveType, Int::class.javaPrimitiveType, Intent::class.java,
    )
    callback.isAccessible = true
    callback.invoke(activity, requestCode, resultCode, Intent().putExtra("SCAN_RESULT", contents))
}

class PairedCaptureTest {
    @Test
    fun notificationDenialDoesNotStartCapture() {
        assumeTrue("notification permission is available on Android 13+", android.os.Build.VERSION.SDK_INT >= 33)
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        // Revoking a granted runtime permission kills this process on the Android 17 image, so the
        // denial path needs a permission that has not been granted yet.
        assumeTrue(
            "notification permission is already granted; revoke it while the app is stopped first",
            instrumentation.targetContext.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED,
        )
        val automation = instrumentation.uiAutomation
        val packageName = instrumentation.targetContext.packageName
        automation.executeShellCommand("pm grant $packageName android.permission.RECORD_AUDIO").close()
        automation.executeShellCommand("pm revoke $packageName android.permission.POST_NOTIFICATIONS").close()
        automation.executeShellCommand("pm clear-permission-flags $packageName android.permission.POST_NOTIFICATIONS user-set user-fixed").close()
        try {
            ActivityScenario.launch(LabActivity::class.java).use { scenario ->
                scenario.onActivity { activity ->
                    find(activity.window.decorView) { it is Button && it.text.toString() == "Start ADB capture" }.performClick()
                }
                assertTrue("notification permission dialog missing", clickNodeById(automation, "com.android.permissioncontroller:id/permission_deny_button"))
                var denied = false
                val deadline = SystemClock.elapsedRealtime() + 5_000
                while (!denied && SystemClock.elapsedRealtime() < deadline) {
                    scenario.onActivity { activity ->
                        denied = containsStatus(activity.window.decorView, "Status: Notification permission is required")
                        if (denied) assertTrue("capture remained busy after denial", LabStatus.captureAdmission.canBegin())
                    }
                    if (!denied) SystemClock.sleep(50)
                }
                assertTrue("notification denial not reported", denied)
                scenario.onActivity { activity ->
                    find(activity.window.decorView) { it is Button && it.text.toString() == "Start ADB capture" }.performClick()
                }
                assertTrue("notification permission retry missing", clickNodeById(automation, "com.android.permissioncontroller:id/permission_allow_button"))
                assertTrue("screen-capture consent missing after notification grant", clickNode(automation, "Share one app"))
                automation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
                automation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
            }
        } finally {
            automation.executeShellCommand("pm grant $packageName android.permission.POST_NOTIFICATIONS").close()
        }
    }

    @Test
    fun captures_tone_after_pairing_and_stops() = runCapture()

    @Test
    fun captures_after_refused_connection_is_retried() {
        assumeTrue("retry test requires a gated desktop listener", InstrumentationRegistry.getArguments().getString("retryGate") == "true")
        runCapture(expectConnectionRetry = true)
    }

    @Test
    fun captures_after_scanned_invitation() = runCapture(startFromScan = true)

    @Test
    fun captures_when_next_invitation_changes_during_consent() = runCapture(startFromScan = true, changeSetupDuringConsent = true)

    @Test
    fun captures_when_manual_control_port_changes_during_consent() = runCapture(changeManualPortDuringConsent = true)

    @Test
    fun captures_after_pasted_invitation() = runCapture(startFromPaste = true)

    @Test
    fun keeps_capturing_tone_after_activity_recreation() = runCapture(recreate = true)

    @Test
    fun tone_follows_active_capture_usage() = runCapture(changeUsage = true)

    @Test
    fun captures_again_after_stopping() {
        runCapture()
        runCapture()
    }

    @Test
    fun keeps_service_active_while_screen_is_off() = runCapture(screenOff = true)

    @Test
    fun reports_preparation_before_capture() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        var prepared = false
        var capturedAfterPreparation = false
        val observer: (String) -> Unit = { message ->
            if (message == "Preparing audio capture and encoder…") prepared = true
            if (message.startsWith("Capturing audio") && prepared) capturedAfterPreparation = true
        }
        instrumentation.runOnMainSync { LabStatus.observe(observer) }
        try {
            runCapture()
            instrumentation.runOnMainSync {
                assertTrue("preparation was not reported before capture", capturedAfterPreparation)
            }
        } finally {
            instrumentation.runOnMainSync { LabStatus.remove(observer) }
        }
    }

    @Test
    fun reconnects_after_desktop_disconnect_without_restarting_capture() {
        assumeTrue("reconnect test requires --disconnect-after-ms with --keep-listening", InstrumentationRegistry.getArguments().getString("reconnectTest") == "true")
        runCapture(expectReconnect = true)
    }

    @Test
    fun stops_after_repeated_short_sessions() {
        assumeTrue("short-session test requires repeated injected disconnects", InstrumentationRegistry.getArguments().getString("repeatedReconnectTest") == "true")
        runCapture(repeatedReconnects = true)
    }

    @Test
    fun stops_capture_during_reconnect_without_restarting_session() {
        assumeTrue("reconnect test requires --disconnect-after-ms with --keep-listening", InstrumentationRegistry.getArguments().getString("reconnectTest") == "true")
        runCapture(stopDuringReconnect = true)
    }

    @Test
    fun retries_capture_after_reconnect_attempts_are_exhausted() {
        assumeTrue("recovery test requires --disconnect-after-ms and --reject-starts with --keep-listening", InstrumentationRegistry.getArguments().getString("recoveryTest") == "true")
        runCapture(retryAfterReconnectExhaustion = true)
    }

    @Test
    fun returns_to_active_capture_from_notification() = runCapture(notificationReturn = true)

    @Test
    fun mutes_and_resumes_sending_during_capture() = runCapture(testMute = true)

    @Test
    fun adjusts_and_resets_sender_gain_during_capture() = runCapture(testGain = true)

    @Test
    fun notification_reports_local_capture_signal() = runCapture(testNotificationSignal = true)

    @Test
    fun plays_latency_probe_during_paired_capture() = runCapture(testLatencyProbe = true)

    @Test
    fun keeps_phone_audio_playing_without_feedback() = runCapture(localPlayback = true)

    @Test
    fun keeps_paired_capture_for_requested_soak_duration() {
        val seconds = InstrumentationRegistry.getArguments().getString("soakSeconds")?.toLongOrNull()
        assumeTrue("soakSeconds must be provided", seconds != null)
        val durationSeconds = requireNotNull(seconds)
        require(durationSeconds in 10..86_400) { "soakSeconds must be 10 to 86400" }
        runCapture(soakSeconds = durationSeconds)
    }

    private fun runCapture(expectReconnect: Boolean = false, repeatedReconnects: Boolean = false, stopDuringReconnect: Boolean = false, retryAfterReconnectExhaustion: Boolean = false, screenOff: Boolean = false, notificationReturn: Boolean = false, startFromScan: Boolean = false, startFromPaste: Boolean = false, recreate: Boolean = false, changeUsage: Boolean = false, testMute: Boolean = false, expectConnectionRetry: Boolean = false, changeSetupDuringConsent: Boolean = false, changeManualPortDuringConsent: Boolean = false, testNotificationSignal: Boolean = false, testLatencyProbe: Boolean = false, testGain: Boolean = false, localPlayback: Boolean = false, soakSeconds: Long? = null) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val args = InstrumentationRegistry.getArguments()
        var stopAcknowledgement = "unavailable"
        assumeTrue(
            "paired audio lab requires pairingInvitationHex or pairingSpkiHex",
            args.containsKey("pairingInvitationHex") || args.containsKey("pairingSpkiHex"),
        )
        val pin = args.getString("pairingSpkiHex")
        if (startFromScan) assumeTrue("scan test requires pairingInvitationHex", args.containsKey("pairingInvitationHex"))
        if (startFromPaste) assumeTrue("paste test requires pairingInvitationHex", args.containsKey("pairingInvitationHex"))
        if (changeManualPortDuringConsent) assumeTrue("manual port test requires pairingSpkiHex and pairingPort", args.containsKey("pairingSpkiHex") && args.containsKey("pairingPort"))
        ActivityScenario.launch<LabActivity>(Intent(instrumentation.targetContext, LabActivity::class.java)).use { scenario ->
            // A failed earlier test can leave its capture running, which would hide this test's own consent flow.
            assertTrue("a capture left by an earlier test did not stop", stopLeftoverCapture(scenario))
            scenario.onActivity { activity ->
                (find(activity.window.decorView) {
                    it is Spinner && it.contentDescription == "Playback usage for capture"
                } as Spinner).setSelection(if (changeUsage) 1 else 0)
                (find(activity.window.decorView) {
                    it is Switch && it.contentDescription == "Phone audio playback for capture"
                } as Switch).isChecked = localPlayback
            }
            instrumentation.waitForIdleSync()
            (args.getString("bitrateKbps") ?: "96").let { requested ->
                val position = listOf("64", "96", "128").indexOf(requested)
                require(position >= 0) { "unsupported test bitrate" }
                scenario.onActivity { activity ->
                    val spinner = find(activity.window.decorView) {
                        it is Spinner && it.contentDescription == "Opus target bitrate for capture"
                    } as Spinner
                    spinner.setSelection(position)
                }
                instrumentation.waitForIdleSync()
            }
            scenario.onActivity { activity ->
                val root = activity.window.decorView
                args.getString("bitrateKbps")?.let { requested ->
                    val spinner = find(root) {
                        it is Spinner && it.contentDescription == "Opus target bitrate for capture"
                    } as Spinner
                    assertEquals("$requested kbps", spinner.selectedItem)
                }
                args.getString("mediaHost")?.let { mediaHost ->
                    (find(root) { it is EditText && it.contentDescription == "Desktop IPv4 address for UDP" } as EditText)
                        .setText(mediaHost)
                }
                (find(root) { it is EditText && it.contentDescription == "Desktop UDP port" } as EditText)
                    .setText(args.getString("mediaPort") ?: DEFAULT_LAB_MEDIA_PORT.toString())
                if (changeUsage) {
                    (find(root) { it is Spinner && it.contentDescription == "Playback usage for capture" } as Spinner)
                        .setSelection(1)
                }
                find(root) { it is Button && it.text.toString().equals("Start test tone", true) }.performClick()
                if (startFromScan) {
                    deliverScannerResult(activity, 4, Activity.RESULT_OK, args.getString("pairingInvitationHex"))
                } else if (startFromPaste) {
                    (find(root) { it is EditText && it.contentDescription == "Lab invitation payload" } as EditText)
                        .setText(requireNotNull(args.getString("pairingInvitationHex")))
                    find(root) { it is Button && it.text.toString() == "Apply invitation and start paired capture" }.performClick()
                } else {
                    args.getString("pairingInvitationHex")?.let { payload ->
                        (find(root) { it is EditText && it.contentDescription == "Lab invitation payload" } as EditText)
                            .setText(payload)
                        find(root) { it is Button && it.text.toString().equals("Apply invitation payload", true) }.performClick()
                    } ?: run {
                        (find(root) { it is EditText && it.contentDescription == "Paired lab desktop SPKI" } as EditText)
                            .setText(requireNotNull(pin))
                        args.getString("pairingHost")?.let { host ->
                            (find(root) { it is EditText && it.contentDescription == "Paired control IPv4 address" } as EditText).setText(host)
                        }
                        args.getString("pairingPort")?.let { port ->
                            (find(root) { it is EditText && it.contentDescription == "Paired control TCP port" } as EditText).setText(port)
                        }
                    }
                    find(root) { it is Button && it.text.toString().equals("Start paired UDP capture", true) }.performClick()
                }
            }
            val automation = instrumentation.uiAutomation
            if (changeManualPortDuringConsent) {
                scenario.onActivity { activity ->
                    (find(activity.window.decorView) { it is EditText && it.contentDescription == "Paired control TCP port" } as EditText).setText("1")
                }
            }
            if (changeSetupDuringConsent) {
                scenario.onActivity { activity ->
                    activity.applyScannedInvitation("SONIMESH-LAB1:39095:${labHex(labInvitation("ab".repeat(32)))}")
                    val port = find(activity.window.decorView) { it is EditText && it.contentDescription == "Desktop UDP port" } as EditText
                    assertEquals("39095", port.text.toString())
                }
            }
            if (android.os.Build.VERSION.SDK_INT >= 33 &&
                instrumentation.targetContext.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) {
                assertTrue("notification permission dialog missing", clickNodeById(automation, "com.android.permissioncontroller:id/permission_allow_button"))
            }
            assertTrue("screen-capture selector missing", clickNode(automation, "Share one app"))
            assertTrue("entire-screen option missing", clickNode(automation, "Share entire screen"))
            assertTrue("screen-capture consent missing", clickNode(automation, "Share screen"))
            if (expectConnectionRetry) {
                var retrying = false
                val retryDeadline = SystemClock.elapsedRealtime() + 5_000
                while (!retrying && SystemClock.elapsedRealtime() < retryDeadline) {
                    scenario.onActivity { activity ->
                        retrying = containsStatus(activity.window.decorView, "Status: Desktop listener is not ready. Retrying connection")
                    }
                    if (!retrying) SystemClock.sleep(50)
                }
                assertTrue("connection retry was not reported", retrying)
                val manager = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
                assertEquals("Transport: paired UDP · Connecting to desktop",
                    manager.activeNotifications.firstOrNull { it.id == 1 }?.notification?.extras?.getString(Notification.EXTRA_TEXT))
                instrumentation.sendStatus(1, Bundle().apply { putString("pairedCapture", "retrying") })
                DatagramSocket().use { socket ->
                    val marker = byteArrayOf(1)
                    socket.send(DatagramPacket(marker, marker.size, InetAddress.getByName("10.0.2.2"), 47611))
                }
            }
            var capturing = false
            val deadline = SystemClock.elapsedRealtime() + 20_000
            while (!capturing && SystemClock.elapsedRealtime() < deadline) {
                scenario.onActivity { activity ->
                    capturing = containsStatus(activity.window.decorView, "Status: Capturing audio")
                }
                if (!capturing) SystemClock.sleep(100)
            }
            if (!capturing) {
                var observation = "unavailable"
                scenario.onActivity { activity ->
                    val root = activity.window.decorView
                    observation = listOf("Status:", "Capture signal:", "Capture duration:", "Media packets sent:").joinToString("; ") { prefix ->
                        (find(root) { it is TextView && it.text.toString().startsWith(prefix) } as TextView).text.toString()
                    } + "; test tone playing: ${activity.isTestTonePlaying()}"
                }
                throw AssertionError("capture did not start: $observation")
            }
            var sentPackets = 0L
            val packetDeadline = SystemClock.elapsedRealtime() + 10_000
            while (sentPackets == 0L && SystemClock.elapsedRealtime() < packetDeadline) {
                scenario.onActivity { activity ->
                    val packetStatus = find(activity.window.decorView) {
                        it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                    } as TextView
                    sentPackets = packetStatus.text.toString().substringAfter(": ").toLong()
                }
                if (sentPackets == 0L) SystemClock.sleep(100)
            }
            assertTrue("capture became active without sending media packets", sentPackets > 0)
            if (testGain) {
                scenario.onActivity { activity ->
                    val slider = find(activity.window.decorView) {
                        it is SeekBar && it.contentDescription == "Sender gain"
                    } as SeekBar
                    assertTrue("sender gain slider unavailable", slider.isEnabled)
                    assertEquals(20, slider.progress)
                    val args = Bundle().apply {
                        putFloat(android.view.accessibility.AccessibilityNodeInfo.ACTION_ARGUMENT_PROGRESS_VALUE, 30f)
                    }
                    assertTrue("gain adjustment was rejected", slider.performAccessibilityAction(
                        android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS.id, args,
                    ))
                }
                var adjusted = false
                val gainDeadline = SystemClock.elapsedRealtime() + 5_000
                while (!adjusted && SystemClock.elapsedRealtime() < gainDeadline) {
                    scenario.onActivity { activity ->
                        adjusted = containsStatus(activity.window.decorView, "Sender gain: 150%") &&
                            LabStatus.copyableEvidence().contains("Sender gain (last known): 150%")
                    }
                    if (!adjusted) SystemClock.sleep(50)
                }
                assertTrue("service did not apply sender gain", adjusted)
                scenario.recreate()
                scenario.onActivity { activity ->
                    assertTrue(containsStatus(activity.window.decorView, "Sender gain: 150%"))
                    find(activity.window.decorView) {
                        it is Button && it.text.toString() == "Reset sender gain to 100%"
                    }.performClick()
                }
                var reset = false
                val resetDeadline = SystemClock.elapsedRealtime() + 5_000
                while (!reset && SystemClock.elapsedRealtime() < resetDeadline) {
                    scenario.onActivity { activity ->
                        reset = containsStatus(activity.window.decorView, "Sender gain: 100%") &&
                            LabStatus.copyableEvidence().contains("Sender gain (last known): 100%")
                    }
                    if (!reset) SystemClock.sleep(50)
                }
                assertTrue("service did not reset sender gain", reset)
            }
            if (testNotificationSignal) {
                val manager = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
                fun notification() = manager.activeNotifications.firstOrNull { it.id == 1 }?.notification
                fun awaitSignal(label: String) {
                    val signalDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (SystemClock.elapsedRealtime() < signalDeadline) {
                        if (notification()?.extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()?.contains(label) == true) return
                        SystemClock.sleep(100)
                    }
                    error("capture notification did not report $label")
                }
                awaitSignal("Capture signal detected")
                automation.executeShellCommand("input keyevent KEYCODE_HOME").close()
                awaitSignal("No capturable audio detected")
                requireNotNull(notification()?.contentIntent).send()
                val returnDeadline = SystemClock.elapsedRealtime() + 10_000
                while (automation.rootInActiveWindow?.packageName?.toString() != instrumentation.targetContext.packageName &&
                    SystemClock.elapsedRealtime() < returnDeadline) SystemClock.sleep(100)
                scenario.onActivity { activity ->
                    find(activity.window.decorView) { it is Button && it.text.toString().equals("Start test tone", true) }.performClick()
                }
                awaitSignal("Capture signal detected")
            }
            if (expectConnectionRetry) {
                val notification = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
                    .activeNotifications.firstOrNull { it.id == 1 }?.notification
                assertEquals("Transport: paired UDP", notification?.extras?.getString(Notification.EXTRA_TEXT))
            }
            scenario.onActivity { activity ->
                val usage = if (changeUsage) "Media" else "All supported usages"
                val bitrate = args.getString("bitrateKbps") ?: "96"
                assertTrue(containsStatus(activity.window.decorView, "Session request: $usage, $bitrate kbps target"))
                val port = args.getString("expectedMediaPort") ?: args.getString("mediaPort") ?: DEFAULT_LAB_MEDIA_PORT.toString()
                find(activity.window.decorView) { it is TextView && it.text.toString().lineSequence().any { line -> line == "Requested UDP port: $port" } }
                find(activity.window.decorView) {
                    it is TextView && it.text.toString().matches(Regex("Sender queue drops: [0-9]+"))
                }
                find(activity.window.decorView) {
                    it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                }
                find(activity.window.decorView) { it is Button && it.text.toString().equals("Start paired UDP capture", true) }.performClick()
                assertTrue(
                    "duplicate capture request replaced the active capture status",
                    containsStatus(activity.window.decorView, "Status: Capturing audio"),
                )
                if (startFromPaste) {
                    val invitation = find(activity.window.decorView) { it is EditText && it.contentDescription == "Lab invitation payload" } as EditText
                    invitation.setText("draft")
                    find(activity.window.decorView) { it is Button && it.text.toString() == "Apply invitation and start paired capture" }.performClick()
                    assertEquals("draft", invitation.text.toString())
                    assertTrue(containsStatus(activity.window.decorView, "Status: Capturing audio"))
                }
            }
            if (testLatencyProbe) {
                scenario.onActivity { activity ->
                    find(activity.window.decorView) { it is Button && it.text.toString() == "Stop test tone" }.performClick()
                }
                fun hasSignal(label: String): Boolean {
                    var found = false
                    scenario.onActivity { activity -> found = containsStatus(activity.window.decorView, "Capture signal: $label") }
                    return found
                }
                val quietDeadline = SystemClock.elapsedRealtime() + 10_000
                while (!hasSignal("no capturable audio") && SystemClock.elapsedRealtime() < quietDeadline) SystemClock.sleep(100)
                assertTrue("capture did not become silent", hasSignal("no capturable audio"))
                scenario.onActivity { activity ->
                    find(activity.window.decorView) { it is Button && it.text.toString() == "Play latency probe" }.performClick()
                    find(activity.window.decorView) { it is Button && it.text.toString() == "Stop latency probe" }
                }
                val signalDeadline = SystemClock.elapsedRealtime() + 5_000
                while (!hasSignal("signal detected") && SystemClock.elapsedRealtime() < signalDeadline) SystemClock.sleep(100)
                assertTrue("latency probe was not captured", hasSignal("signal detected"))
                val finishDeadline = SystemClock.elapsedRealtime() + 8_000
                var finished = false
                while (!finished && SystemClock.elapsedRealtime() < finishDeadline) {
                    scenario.onActivity { activity ->
                        finished = runCatching { find(activity.window.decorView) { it is Button && it.text.toString() == "Play latency probe" } }.isSuccess
                    }
                    if (!finished) SystemClock.sleep(100)
                }
                assertTrue("latency probe did not finish", finished)
                scenario.onActivity { activity ->
                    find(activity.window.decorView) { it is Button && it.text.toString() == "Start test tone" }.performClick()
                }
            }
            if (repeatedReconnects) {
                var retryAvailable = false
                var recoveries = 0
                val reconnectObserver: (String) -> Unit = { message ->
                    if (message.startsWith("Desktop connection restored.")) recoveries++
                }
                scenario.onActivity { LabStatus.observe(reconnectObserver) }
                val recoveryDeadline = SystemClock.elapsedRealtime() + 120_000
                while (!retryAvailable && SystemClock.elapsedRealtime() < recoveryDeadline) {
                    scenario.onActivity { activity ->
                        val root = activity.window.decorView
                        retryAvailable = LabStatus.captureAdmission.canBegin() &&
                            containsStatus(root, "Status: Desktop connection could not stay connected after 12 attempts") &&
                            runCatching {
                                find(root) { it is Button && it.text.toString() == "Retry capture with current setup" && it.visibility == View.VISIBLE }
                            }.isSuccess
                    }
                    if (!retryAvailable) SystemClock.sleep(100)
                }
                scenario.onActivity { LabStatus.remove(reconnectObserver) }
                assertTrue("short sessions did not exhaust reconnect attempts", retryAvailable)
                assertTrue("test did not observe repeated successful reconnections", recoveries >= 2)
                val cleanupDeadline = SystemClock.elapsedRealtime() + 10_000
                var stopped = false
                while (!stopped && SystemClock.elapsedRealtime() < cleanupDeadline) {
                    @Suppress("DEPRECATION")
                    val services = instrumentation.targetContext.getSystemService(ActivityManager::class.java)
                        .getRunningServices(Int.MAX_VALUE)
                    stopped = services.none { it.service.className == LabCaptureService::class.java.name } &&
                        Thread.getAllStackTraces().keys.none {
                            it.name == "audio-lab-paired-session" || it.name == "audio-lab-paired-sender"
                        }
                    if (!stopped) SystemClock.sleep(100)
                }
                assertTrue("capture service or paired worker remained alive after reconnect exhaustion", stopped)
                return
            } else if (expectReconnect || stopDuringReconnect || retryAfterReconnectExhaustion) {
                instrumentation.sendStatus(1, Bundle().apply { putString("pairedCapture", "ready") })
                if (expectReconnect) automation.executeShellCommand("input keyevent KEYCODE_HOME").close()
                var disconnected = false
                val disconnectDeadline = SystemClock.elapsedRealtime() + 20_000
                while (!disconnected && SystemClock.elapsedRealtime() < disconnectDeadline) {
                    if (expectReconnect) {
                        val notification = instrumentation.targetContext
                            .getSystemService(NotificationManager::class.java)
                            .activeNotifications.firstOrNull { it.id == 1 }?.notification
                        disconnected = notification?.extras?.getString(Notification.EXTRA_TEXT) ==
                            "Transport: paired UDP · Reconnecting to desktop"
                    } else {
                        scenario.onActivity { activity ->
                            disconnected = containsStatus(activity.window.decorView, "Status: Desktop connection lost. Reconnecting")
                        }
                    }
                    if (!disconnected) SystemClock.sleep(100)
                }
                assertTrue("desktop disconnect was not reported", disconnected)
                if (expectReconnect) {
                    val manager = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
                    val notification = manager.activeNotifications.firstOrNull { it.id == 1 }?.notification
                    requireNotNull(notification?.contentIntent) { "reconnecting notification has no open action" }.send()
                    val returnDeadline = SystemClock.elapsedRealtime() + 10_000
                    var returned = false
                    while (!returned && SystemClock.elapsedRealtime() < returnDeadline) {
                        returned = automation.rootInActiveWindow?.packageName?.toString() ==
                            instrumentation.targetContext.packageName
                        if (!returned) SystemClock.sleep(100)
                    }
                    assertTrue("notification did not return to capture activity", returned)
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) {
                            it is Button && it.text.toString() == "Start test tone"
                        }.performClick()
                    }
                    var signalResumed = false
                    val signalDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!signalResumed && SystemClock.elapsedRealtime() < signalDeadline) {
                        scenario.onActivity { activity ->
                            signalResumed = containsStatus(activity.window.decorView, "Capture signal: signal detected")
                        }
                        if (!signalResumed) SystemClock.sleep(100)
                    }
                    assertTrue("capture signal did not resume after returning from the reconnect notification", signalResumed)
                }
                if (retryAfterReconnectExhaustion) {
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) { it is Button && it.text.toString() == "Stop test tone" }.performClick()
                    }
                    var silent = false
                    val silentDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!silent && SystemClock.elapsedRealtime() < silentDeadline) {
                        scenario.onActivity { activity ->
                            val root = activity.window.decorView
                            silent = containsStatus(root, "Capture signal: no capturable audio")
                            assertTrue("signal change replaced reconnect status",
                                containsStatus(root, "Status: Desktop connection lost. Reconnecting"))
                        }
                        if (!silent) SystemClock.sleep(100)
                    }
                    assertTrue("capture signal did not report silence during reconnect", silent)
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) { it is Button && it.text.toString() == "Start test tone" }.performClick()
                    }
                    var signal = false
                    val signalDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!signal && SystemClock.elapsedRealtime() < signalDeadline) {
                        scenario.onActivity { activity ->
                            val root = activity.window.decorView
                            signal = containsStatus(root, "Capture signal: signal detected")
                            assertTrue("signal recovery replaced reconnect status",
                                containsStatus(root, "Status: Desktop connection lost. Reconnecting"))
                        }
                        if (!signal) SystemClock.sleep(100)
                    }
                    assertTrue("capture signal did not recover during reconnect", signal)
                    var retryAvailable = false
                    val retryDeadline = SystemClock.elapsedRealtime() + 60_000
                    while (!retryAvailable && SystemClock.elapsedRealtime() < retryDeadline) {
                        scenario.onActivity { activity ->
                            val root = activity.window.decorView
                            retryAvailable = LabStatus.captureAdmission.canBegin() &&
                                containsStatus(root, "Status: Desktop connection could not stay connected after 12 attempts") &&
                                runCatching {
                                    find(root) { it is Button && it.text.toString() == "Retry capture with current setup" && it.visibility == View.VISIBLE }
                                }.isSuccess
                        }
                        if (!retryAvailable) SystemClock.sleep(100)
                    }
                    assertTrue("retry did not become available after reconnect attempts were exhausted", retryAvailable)
                    scenario.onActivity { activity ->
                        val root = activity.window.decorView
                        assertTrue(containsStatus(root, "Retry transport: paired UDP. Current settings will be used."))
                        (find(root) { it is Spinner && it.contentDescription == "Opus target bitrate for capture" } as Spinner)
                            .setSelection(0)
                    }
                    instrumentation.waitForIdleSync()
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) {
                            it is Button && it.text.toString() == "Retry capture with current setup"
                        }.performClick()
                    }
                    assertTrue("screen-capture selector missing after retry", clickNode(automation, "Share one app"))
                    assertTrue("entire-screen option missing after retry", clickNode(automation, "Share entire screen"))
                    assertTrue("screen-capture consent missing after retry", clickNode(automation, "Share screen"))
                    var capturingAgain = false
                    var retryStatus = "unavailable"
                    var retryAdmissionCanBegin = true
                    val captureDeadline = SystemClock.elapsedRealtime() + 20_000
                    while (!capturingAgain && SystemClock.elapsedRealtime() < captureDeadline) {
                        scenario.onActivity { activity ->
                            val root = activity.window.decorView
                            retryStatus = runCatching {
                                find(root) { it is TextView && it.text.toString().startsWith("Status:") }
                                    .let { (it as TextView).text.toString() }
                            }.getOrDefault("status unavailable")
                            retryAdmissionCanBegin = LabStatus.captureAdmission.canBegin()
                            capturingAgain = retryStatus.startsWith("Status: Capturing audio") && !retryAdmissionCanBegin
                        }
                        if (!capturingAgain) SystemClock.sleep(100)
                    }
                    assertTrue(
                        "manual retry did not start a new paired capture (status=$retryStatus, admissionCanBegin=$retryAdmissionCanBegin)",
                        capturingAgain,
                    )
                    // Projection consent moves the activity to the background and its lifecycle
                    // intentionally stops the prior test tone. Start a fresh source for this
                    // newly authorized capture before requiring signal or media recovery.
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) {
                            it is Button && it.text.toString() == "Start test tone"
                        }.performClick()
                    }
                    scenario.onActivity { activity ->
                        val root = activity.window.decorView
                        assertEquals(
                            "manual retry should not require pasting the applied invitation again",
                            "",
                            (find(root) { it is EditText && it.contentDescription == "Lab invitation payload" } as EditText).text.toString(),
                        )
                        assertTrue(
                            "paired setup was not retained for manual retry",
                            (find(root) { it is EditText && it.contentDescription == "Paired lab desktop SPKI" } as EditText).text.isNotEmpty(),
                        )
                        val expectedMediaPort = args.getString("expectedMediaPort") ?: args.getString("mediaPort")
                        expectedMediaPort?.let { expected ->
                            assertEquals(
                                "manual retry changed the applied invitation's media port",
                                expected,
                                (find(root) { it is EditText && it.contentDescription == "Desktop UDP port" } as EditText).text.toString(),
                            )
                        }
                        assertTrue("retry did not use the updated bitrate", containsStatus(activity.window.decorView,
                            "Session request: All supported usages, 64 kbps target"))
                    }
                    var resumedMedia = false
                    val mediaDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!resumedMedia && SystemClock.elapsedRealtime() < mediaDeadline) {
                        scenario.onActivity { activity ->
                            val root = activity.window.decorView
                            val sent = find(root) {
                                it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                            } as TextView
                            resumedMedia = sent.text.toString().substringAfter(": ").toLong() >= 25 &&
                                containsStatus(root, "Capture signal: signal detected")
                        }
                        if (!resumedMedia) SystemClock.sleep(100)
                    }
                    assertTrue("manual retry did not resume sending captured signal", resumedMedia)
                    SystemClock.sleep(3_000)
                }
                if (stopDuringReconnect) {
                    scenario.onActivity { activity ->
                        val stop = find(activity.window.decorView) {
                            it is Button && it.text.toString() == "Stop capture"
                        } as Button
                        assertTrue("stop control is unavailable during reconnect", stop.isEnabled)
                        assertTrue("stop control rejected reconnect cancellation", stop.performClick())
                    }
                }
                if (!stopDuringReconnect && !retryAfterReconnectExhaustion) {
                    var observedDuration: Long? = null
                    val durationObserver: (Long?) -> Unit = { observedDuration = it }
                    scenario.onActivity { LabStatus.observeCaptureDuration(durationObserver) }
                    val durationBeforeReconnect = observedDuration ?: 0L
                    scenario.onActivity { activity ->
                        assertTrue("capture service stopped while reconnecting", !LabStatus.captureAdmission.canBegin())
                    }
                    var restored = false
                    val reconnectDeadline = SystemClock.elapsedRealtime() + 20_000
                    while (!restored && SystemClock.elapsedRealtime() < reconnectDeadline) {
                        scenario.onActivity { activity ->
                            restored = containsStatus(activity.window.decorView, "Status: Desktop connection restored.")
                        }
                        if (!restored) SystemClock.sleep(100)
                    }
                    assertTrue("desktop session did not recover", restored)
                    if (expectReconnect) {
                        val notification = instrumentation.targetContext
                            .getSystemService(NotificationManager::class.java)
                            .activeNotifications.firstOrNull { it.id == 1 }?.notification
                        assertEquals(
                            "Transport: paired UDP · Desktop reconnected",
                            notification?.extras?.getString(Notification.EXTRA_TEXT),
                        )
                    }
                    var durationAdvanced = false
                    val durationDeadline = SystemClock.elapsedRealtime() + 3_000
                    while (!durationAdvanced && SystemClock.elapsedRealtime() < durationDeadline) {
                        scenario.onActivity {
                            durationAdvanced = (observedDuration ?: 0L) > durationBeforeReconnect
                            assertTrue("capture service stopped after reconnect", !LabStatus.captureAdmission.canBegin())
                        }
                        if (!durationAdvanced) SystemClock.sleep(100)
                    }
                    scenario.onActivity { LabStatus.removeCaptureDuration(durationObserver) }
                    assertTrue("capture duration did not continue across reconnect", durationAdvanced)
                    var packetsBeforeReconnectDrain = 0L
                    scenario.onActivity { activity ->
                        val sent = find(activity.window.decorView) {
                            it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                        } as TextView
                        packetsBeforeReconnectDrain = sent.text.toString().substringAfter(": ").toLong()
                    }
                    SystemClock.sleep(3_000)
                    scenario.onActivity { activity ->
                        val sent = find(activity.window.decorView) {
                            it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                        } as TextView
                        val packetsAfterReconnectDrain = sent.text.toString().substringAfter(": ").toLong()
                        assertTrue(
                            "media packets did not continue after desktop reconnect",
                            packetsAfterReconnectDrain > packetsBeforeReconnectDrain,
                        )
                    }
                }
            } else {
                if (testMute) {
                    // Leave complete receiver observation windows on each side of the switch.
                    SystemClock.sleep(3_000)
                    val manager = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
                    fun notificationAction(title: String): Notification.Action? =
                        manager.activeNotifications.firstOrNull { it.id == 1 }?.notification?.actions
                            ?.firstOrNull { it.title.toString() == title }
                    fun awaitAction(title: String): Notification.Action {
                        val deadline = SystemClock.elapsedRealtime() + 5_000
                        while (SystemClock.elapsedRealtime() < deadline) {
                            notificationAction(title)?.let { return it }
                            SystemClock.sleep(50)
                        }
                        error("notification action missing: $title")
                    }
                    var packetsBeforeMute = 0L
                    scenario.onActivity { activity ->
                        val count = find(activity.window.decorView) {
                            it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                        } as TextView
                        packetsBeforeMute = count.text.toString().substringAfter(": ").toLong()
                        val control = find(activity.window.decorView) { it is Switch && it.text.toString() == "Mute sending" } as Switch
                        assertTrue("mute control is unavailable", control.isEnabled && !control.isChecked)
                    }
                    automation.executeShellCommand("input keyevent KEYCODE_HOME").close()
                    awaitAction("Mute sending").actionIntent.send()
                    awaitAction("Unmute sending")
                    assertEquals(
                        "Transport: paired UDP · Sending muted",
                        manager.activeNotifications.firstOrNull { it.id == 1 }?.notification
                            ?.extras?.getString(Notification.EXTRA_TEXT),
                    )
                    SystemClock.sleep(2_000)
                    requireNotNull(manager.activeNotifications.firstOrNull { it.id == 1 }?.notification?.contentIntent).send()
                    val returnDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (automation.rootInActiveWindow?.packageName?.toString() != instrumentation.targetContext.packageName &&
                        SystemClock.elapsedRealtime() < returnDeadline) {
                        SystemClock.sleep(50)
                    }
                    assertEquals("capture activity did not return", instrumentation.targetContext.packageName,
                        automation.rootInActiveWindow?.packageName?.toString())
                    scenario.onActivity { activity ->
                        val control = find(activity.window.decorView) { it is Switch && it.text.toString() == "Mute sending" } as Switch
                        assertTrue("notification mute did not update activity", control.isChecked)
                    }
                    var sentWhileMuted = false
                    val muteDeadline = SystemClock.elapsedRealtime() + 5_000
                    while (!sentWhileMuted && SystemClock.elapsedRealtime() < muteDeadline) {
                        scenario.onActivity { activity ->
                            val count = find(activity.window.decorView) {
                                it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                            } as TextView
                            sentWhileMuted = count.text.toString().substringAfter(": ").toLong() > packetsBeforeMute
                        }
                        if (!sentWhileMuted) SystemClock.sleep(100)
                    }
                    assertTrue("media packets did not continue while muted", sentWhileMuted)
                    // The activity-owned test tone stopped when the activity went to the background.
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) {
                            it is Button && it.text.toString() == "Start test tone"
                        }.performClick()
                    }
                    var mutedToneCaptured = false
                    val mutedToneDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!mutedToneCaptured && SystemClock.elapsedRealtime() < mutedToneDeadline) {
                        scenario.onActivity { activity ->
                            mutedToneCaptured = containsStatus(activity.window.decorView, "Status: Capturing audio")
                        }
                        if (!mutedToneCaptured) SystemClock.sleep(100)
                    }
                    assertTrue("capture did not resume after returning from the notification", mutedToneCaptured)
                    SystemClock.sleep(4_000)
                    scenario.recreate()
                    scenario.onActivity { activity ->
                        val control = find(activity.window.decorView) { it is Switch && it.text.toString() == "Mute sending" } as Switch
                        assertTrue("mute state did not survive recreation", control.isEnabled && control.isChecked)
                        assertTrue("capture stopped when muted", containsStatus(activity.window.decorView, "Status: Capturing audio"))
                        control.performClick()
                    }
                    awaitAction("Mute sending")
                    SystemClock.sleep(3_000)
                    scenario.onActivity { activity ->
                        val control = find(activity.window.decorView) { it is Switch && it.text.toString() == "Mute sending" } as Switch
                        assertTrue("unmute did not update control", control.isEnabled && !control.isChecked)
                        control.performClick()
                    }
                    awaitAction("Unmute sending").actionIntent.send()
                    awaitAction("Mute sending")
                    assertEquals(
                        "Transport: paired UDP",
                        manager.activeNotifications.firstOrNull { it.id == 1 }?.notification
                            ?.extras?.getString(Notification.EXTRA_TEXT),
                    )
                    scenario.onActivity { activity ->
                        val control = find(activity.window.decorView) { it is Switch && it.text.toString() == "Mute sending" } as Switch
                        assertTrue("notification unmute did not update activity", !control.isChecked)
                    }
                } else if (changeUsage) {
                    scenario.onActivity { activity ->
                        val root = activity.window.decorView
                        (find(root) { it is Spinner && it.contentDescription == "Playback usage for capture" } as Spinner)
                            .setSelection(2)
                        assertTrue(containsStatus(root, "Session request: Media, ${args.getString("bitrateKbps") ?: "96"} kbps target"))
                        find(root) { it is Button && it.text.toString() == "Stop test tone" }.performClick()
                    }
                    var silent = false
                    val silentDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!silent && SystemClock.elapsedRealtime() < silentDeadline) {
                        scenario.onActivity { activity ->
                            silent = containsStatus(activity.window.decorView, "Status: No capturable audio detected")
                        }
                        if (!silent) SystemClock.sleep(100)
                    }
                    assertTrue("capture did not detect silence after stopping the tone", silent)
                    scenario.recreate()
                    scenario.onActivity { activity ->
                        val root = activity.window.decorView
                        assertEquals(2, (find(root) { it is Spinner && it.contentDescription == "Playback usage for capture" } as Spinner).selectedItemPosition)
                        assertTrue(containsStatus(root, "Session request: Media, ${args.getString("bitrateKbps") ?: "96"} kbps target"))
                        find(root) { it is Button && it.text.toString() == "Start test tone" }.performClick()
                        assertEquals(AudioAttributes.USAGE_MEDIA, activity.testToneUsage())
                    }
                    var signal = false
                    val signalDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!signal && SystemClock.elapsedRealtime() < signalDeadline) {
                        scenario.onActivity { activity ->
                            signal = containsStatus(activity.window.decorView, "Status: Capturing audio")
                        }
                        if (!signal) SystemClock.sleep(100)
                    }
                    assertTrue("capture did not detect the restarted tone", signal)
                    SystemClock.sleep(3_000)
                } else if (recreate) {
                    SystemClock.sleep(3_000)
                    scenario.recreate()
                    SystemClock.sleep(3_000)
                    scenario.onActivity { activity ->
                        assertTrue("test tone stopped after recreation", activity.isTestTonePlaying())
                        assertTrue("capture did not retain signal after recreation",
                            containsStatus(activity.window.decorView, "Status: Capturing audio"))
                    }
                } else if (notificationReturn) {
                    automation.executeShellCommand("input keyevent KEYCODE_HOME").close()
                    val homeDeadline = SystemClock.elapsedRealtime() + 10_000
                    var homeVisible = false
                    while (!homeVisible && SystemClock.elapsedRealtime() < homeDeadline) {
                        val name = automation.rootInActiveWindow?.packageName?.toString()
                        homeVisible = name != null && name != instrumentation.targetContext.packageName
                        if (!homeVisible) SystemClock.sleep(100)
                    }
                    assertTrue("home screen did not appear", homeVisible)
                    val notification = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
                        .activeNotifications.firstOrNull { it.id == 1 }?.notification
                    assertEquals("Transport: paired UDP", notification?.extras?.getString(Notification.EXTRA_TEXT))
                    val manager = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
                    fun duration(): Long? = manager.activeNotifications.firstOrNull { it.id == 1 }
                        ?.notification?.extras?.getString(Notification.EXTRA_SUB_TEXT)
                        ?.let { Regex("Capture duration: ([0-9]+)s").matchEntire(it) }
                        ?.groupValues?.get(1)?.toLongOrNull()
                    val durationDeadline = SystemClock.elapsedRealtime() + 5_000
                    var initialDuration = duration()
                    while (initialDuration == null && SystemClock.elapsedRealtime() < durationDeadline) {
                        SystemClock.sleep(100)
                        initialDuration = duration()
                    }
                    assertTrue("capture notification did not expose a numeric duration", initialDuration != null)
                    val progressionDeadline = SystemClock.elapsedRealtime() + 5_000
                    var currentDuration = duration()
                    while ((currentDuration == null || currentDuration <= requireNotNull(initialDuration)) &&
                        SystemClock.elapsedRealtime() < progressionDeadline) {
                        SystemClock.sleep(100)
                        currentDuration = duration()
                    }
                    assertTrue("capture notification duration did not advance", currentDuration != null && currentDuration > requireNotNull(initialDuration))
                    val silenceDeadline = SystemClock.elapsedRealtime() + 10_000
                    var silent = false
                    while (!silent && SystemClock.elapsedRealtime() < silenceDeadline) {
                        silent = manager.activeNotifications.firstOrNull { it.id == 1 }?.notification
                            ?.extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()
                            ?.contains("No capturable audio detected") == true
                        if (!silent) SystemClock.sleep(100)
                    }
                    assertTrue("background capture did not report silence", silent)
                    requireNotNull(notification?.contentIntent) { "capture notification has no open action" }.send()
                    val returnDeadline = SystemClock.elapsedRealtime() + 10_000
                    var returned = false
                    while (!returned && SystemClock.elapsedRealtime() < returnDeadline) {
                        val root = automation.rootInActiveWindow
                        returned = root?.packageName?.toString() == instrumentation.targetContext.packageName &&
                            root.findAccessibilityNodeInfosByText("Status: No capturable audio detected").isNotEmpty()
                        if (!returned) SystemClock.sleep(100)
                    }
                    assertTrue("notification did not return to active capture", returned)
                    scenario.onActivity { activity ->
                        assertTrue("returning from notification lost capture status",
                            containsStatus(activity.window.decorView, "Status: No capturable audio detected"))
                        assertTrue("capture stopped while backgrounded", !LabStatus.captureAdmission.canBegin())
                        find(activity.window.decorView) { it is Button && it.text.toString().equals("Start test tone", true) }.performClick()
                    }
                    val signalDeadline = SystemClock.elapsedRealtime() + 10_000
                    var signalRestored = false
                    while (!signalRestored && SystemClock.elapsedRealtime() < signalDeadline) {
                        scenario.onActivity { activity ->
                            signalRestored = containsStatus(activity.window.decorView, "Status: Capturing audio")
                        }
                        if (!signalRestored) SystemClock.sleep(100)
                    }
                    assertTrue("capture did not detect the restarted tone", signalRestored)
                } else if (localPlayback) {
                    fun phoneAudio(): LabPhoneAudioStatus? {
                        var status: LabPhoneAudioStatus? = null
                        scenario.onActivity { status = LabStatus.currentPhoneAudio }
                        return status
                    }
                    fun hasStatus(prefix: String): Boolean {
                        var found = false
                        scenario.onActivity { activity -> found = containsStatus(activity.window.decorView, prefix) }
                        return found
                    }
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) {
                            it is TextView && it.text.toString().contains("Phone audio requested: keep playing on this phone")
                        }
                    }
                    val playingDeadline = SystemClock.elapsedRealtime() + 5_000
                    while (!hasStatus("Phone audio: playing") && SystemClock.elapsedRealtime() < playingDeadline) SystemClock.sleep(100)
                    val started = phoneAudio()
                    assertTrue("phone playback did not start: $started", started?.state == LabPhoneAudio.Playing)
                    // More than one status interval, so the played-frame count has been refreshed.
                    SystemClock.sleep(2_500)
                    val advanced = phoneAudio()
                    assertTrue(
                        "phone playback did not advance: $started -> $advanced",
                        requireNotNull(advanced).playedFrames > requireNotNull(started).playedFrames,
                    )
                    assertTrue("capture lost the tone while the phone replayed it", hasStatus("Status: Capturing audio"))
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) {
                            it is Button && it.text.toString() == "Stop test tone"
                        }.performClick()
                    }
                    // With the tone gone, capture must fall silent: the phone's own copy is not captured again.
                    val silentDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!hasStatus("Capture signal: no capturable audio") && SystemClock.elapsedRealtime() < silentDeadline) {
                        SystemClock.sleep(100)
                    }
                    assertTrue("phone playback was captured again: ${phoneAudio()}", hasStatus("Capture signal: no capturable audio"))
                    assertTrue("phone playback stopped with the tone", hasStatus("Phone audio: playing"))
                    scenario.onActivity { activity ->
                        find(activity.window.decorView) {
                            it is Button && it.text.toString() == "Start test tone"
                        }.performClick()
                    }
                    val signalDeadline = SystemClock.elapsedRealtime() + 10_000
                    while (!hasStatus("Status: Capturing audio") && SystemClock.elapsedRealtime() < signalDeadline) {
                        SystemClock.sleep(100)
                    }
                    assertTrue("capture did not detect the restarted tone", hasStatus("Status: Capturing audio"))
                } else if (soakSeconds != null) {
                    val soakStartedAt = SystemClock.elapsedRealtime()
                    var lastReportedSecond = 0L
                    while (SystemClock.elapsedRealtime() - soakStartedAt < soakSeconds * 1_000) {
                        val elapsedSeconds = (SystemClock.elapsedRealtime() - soakStartedAt) / 1_000
                        var active = false
                        var packetsSent = 0L
                        scenario.onActivity { activity ->
                            val root = activity.window.decorView
                            active = containsStatus(root, "Status: Capturing audio") &&
                                !LabStatus.captureAdmission.canBegin()
                            val packetStatus = find(root) {
                                it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                            } as TextView
                            packetsSent = packetStatus.text.toString().substringAfter(": ").toLong()
                        }
                        assertTrue("capture stopped during soak at ${elapsedSeconds}s", active)
                        if (elapsedSeconds - lastReportedSecond >= 60 || elapsedSeconds >= soakSeconds) {
                            instrumentation.sendStatus(1, Bundle().apply {
                                putLong("soakPacketsSent", packetsSent)
                                putLong("soakElapsedSeconds", elapsedSeconds)
                            })
                            lastReportedSecond = elapsedSeconds
                        }
                        val remainingMillis = soakSeconds * 1_000 - (SystemClock.elapsedRealtime() - soakStartedAt)
                        if (remainingMillis > 0) SystemClock.sleep(minOf(1_000L, remainingMillis))
                    }
                    val elapsedSeconds = (SystemClock.elapsedRealtime() - soakStartedAt) / 1_000
                    var packetsSent = 0L
                    scenario.onActivity { activity ->
                        val packetStatus = find(activity.window.decorView) {
                            it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                        } as TextView
                        packetsSent = packetStatus.text.toString().substringAfter(": ").toLong()
                    }
                    instrumentation.sendStatus(1, Bundle().apply {
                        putLong("soakPacketsSent", packetsSent)
                        putLong("soakElapsedSeconds", elapsedSeconds)
                    })
                    assertTrue("soak completed without sending media packets", packetsSent > 0)
                } else if (screenOff) {
                    val power = instrumentation.targetContext.getSystemService(PowerManager::class.java)
                    try {
                        automation.executeShellCommand("input keyevent KEYCODE_SLEEP").close()
                        val sleepDeadline = SystemClock.elapsedRealtime() + 5_000
                        while (power.isInteractive && SystemClock.elapsedRealtime() < sleepDeadline) SystemClock.sleep(100)
                        assertTrue("screen did not turn off", !power.isInteractive)
                        instrumentation.sendStatus(1, Bundle().apply { putString("pairedCapture", "screen-off") })
                        SystemClock.sleep(8_000)
                        assertTrue("screen became interactive during capture", !power.isInteractive)
                        @Suppress("DEPRECATION")
                        val services = instrumentation.targetContext.getSystemService(ActivityManager::class.java)
                            .getRunningServices(Int.MAX_VALUE)
                        assertTrue("capture service stopped with the screen off", services.any {
                            it.service.className == LabCaptureService::class.java.name
                        })
                    } finally {
                        automation.executeShellCommand("input keyevent KEYCODE_WAKEUP").close()
                    }
                } else {
                    SystemClock.sleep(3_000)
                }
            }
            scenario.onActivity { activity ->
                val stopButton = find(activity.window.decorView) {
                    it is Button && it.text.toString() == "Stop capture"
                } as Button
                assertTrue("stop capture control is disabled", stopButton.isEnabled)
                assertTrue("stop capture control did not accept click", stopButton.performClick())
            }
            var stopAccepted = false
            var stopAlreadyCompleted = false
            val stopAcceptedDeadline = SystemClock.elapsedRealtime() + 3_000
            while (!stopAccepted && SystemClock.elapsedRealtime() < stopAcceptedDeadline) {
                scenario.onActivity { activity ->
                    val status = find(activity.window.decorView) {
                        it is TextView && it.text.toString().startsWith("Status:")
                    } as TextView
                    stopAcknowledgement = status.text.toString()
                    stopAlreadyCompleted = stopAcknowledgement.contains("Capture stopped") &&
                        LabStatus.captureAdmission.canBegin()
                    stopAccepted = stopAcknowledgement.contains("Stopping capture") || stopAlreadyCompleted
                }
                if (!stopAccepted) SystemClock.sleep(50)
            }
            assertTrue("service did not acknowledge stop", stopAccepted)
            if (!stopAlreadyCompleted) {
                scenario.onActivity { activity ->
                    val stopButton = find(activity.window.decorView) {
                        it is Button && it.text.toString() == "Stop capture"
                    } as Button
                    assertTrue("repeat stop capture control did not accept click", stopButton.performClick())
                }
            }
            var stopped = false
            var statusAtStopDeadline = "unavailable"
            var publishedStatusAtStopDeadline = "unavailable"
            val stopStatusObserver: (String) -> Unit = { publishedStatusAtStopDeadline = it }
            scenario.onActivity { LabStatus.observe(stopStatusObserver) }
            var serviceAtStopDeadline = true
            var cleanupReadyAtStopDeadline = false
            var workerStacksAtStopDeadline = "unavailable"
            val stopDeadline = SystemClock.elapsedRealtime() + 10_000
            while (!stopped && SystemClock.elapsedRealtime() < stopDeadline) {
                scenario.onActivity { activity ->
                    @Suppress("DEPRECATION")
                    serviceAtStopDeadline = activity.getSystemService(ActivityManager::class.java)
                        .getRunningServices(Int.MAX_VALUE).any { it.service.className == LabCaptureService::class.java.name }
                    cleanupReadyAtStopDeadline = LabStatus.captureAdmission.canBegin()
                    stopped = !serviceAtStopDeadline && cleanupReadyAtStopDeadline
                    if (!stopped) {
                        statusAtStopDeadline = runCatching {
                            find(activity.window.decorView) {
                                it is TextView && it.text.toString().startsWith("Status:")
                            }.let { (it as TextView).text.toString() }
                        }.getOrDefault("status unavailable")
                        if (stopDeadline - SystemClock.elapsedRealtime() <= 250) {
                            workerStacksAtStopDeadline = Thread.getAllStackTraces().entries
                                .filter { it.key.name.startsWith("audio-lab-") }
                                .joinToString("\n") { (thread, stack) ->
                                    "${thread.name} (${thread.state}, interrupted=${thread.isInterrupted}): ${stack.take(8).joinToString(" <- ")}"
                                }
                        }
                    }
                }
                if (!stopped) SystemClock.sleep(100)
            }
            scenario.onActivity { LabStatus.remove(stopStatusObserver) }
            assertTrue(
                "capture service did not stop (servicePresent=$serviceAtStopDeadline, cleanupReady=$cleanupReadyAtStopDeadline, publishedStatus=$publishedStatusAtStopDeadline, stopAcknowledgement=$stopAcknowledgement); $statusAtStopDeadline\n$workerStacksAtStopDeadline",
                stopped,
            )
            val pairedWorkersDeadline = SystemClock.elapsedRealtime() + 2_000
            var pairedWorkersStopped = false
            while (!pairedWorkersStopped && SystemClock.elapsedRealtime() < pairedWorkersDeadline) {
                pairedWorkersStopped = Thread.getAllStackTraces().keys.none {
                    it.name == "audio-lab-paired-session" || it.name == "audio-lab-paired-sender" ||
                        it.name == "audio-lab-local-playback"
                }
                if (!pairedWorkersStopped) SystemClock.sleep(50)
            }
            assertTrue("paired control or media worker remained alive after service cleanup", pairedWorkersStopped)
            if (localPlayback) scenario.onActivity { activity ->
                assertNull("phone playback state outlived capture", LabStatus.currentPhoneAudio)
                assertTrue(containsStatus(activity.window.decorView, "Phone audio: —"))
                assertTrue(LabStatus.copyableEvidence().contains("Phone audio (last known):"))
            }
            if (testMute) scenario.onActivity { activity ->
                val control = find(activity.window.decorView) { it is Switch && it.text.toString() == "Mute sending" } as Switch
                assertTrue("mute control remained active after stop", !control.isEnabled && !control.isChecked)
            }
            if (changeUsage) {
                var finished = false
                val finishDeadline = SystemClock.elapsedRealtime() + 10_000
                while (!finished && SystemClock.elapsedRealtime() < finishDeadline) {
                    scenario.onActivity { finished = LabStatus.captureAdmission.canBegin() }
                    if (!finished) SystemClock.sleep(100)
                }
                assertTrue("capture cleanup did not finish", finished)
                scenario.onActivity { activity ->
                    val root = activity.window.decorView
                    // The activity-owned tone stops when capture ends; a new tone follows the stopped selection.
                    find(root) { it is Button && it.text.toString() == "Start test tone" }.performClick()
                    assertEquals(AudioAttributes.USAGE_GAME, activity.testToneUsage())
                    find(root) { it is Button && it.text.toString() == "Stop test tone" }.performClick()
                }
            }
            scenario.onActivity { activity ->
                val count = find(activity.window.decorView) {
                    it is TextView && it.text.toString().matches(Regex("Sender queue drops: [0-9]+"))
                }
                assertTrue("final sender queue count was not retained", count is TextView)
                val sent = find(activity.window.decorView) {
                    it is TextView && it.text.toString().matches(Regex("Media packets sent: [0-9]+"))
                }
                assertTrue("final sent packet count was not retained", sent is TextView)
            }
            var completionStatus = "unavailable"
            val completionDeadline = SystemClock.elapsedRealtime() + 2_000
            while (completionStatus != "Status: Capture stopped." && SystemClock.elapsedRealtime() < completionDeadline) {
                scenario.onActivity { activity ->
                    completionStatus = runCatching {
                        find(activity.window.decorView) {
                            it is TextView && it.text.toString().startsWith("Status:")
                        }.let { (it as TextView).text.toString() }
                    }.getOrDefault("status unavailable")
                }
                if (completionStatus != "Status: Capture stopped.") SystemClock.sleep(50)
            }
            scenario.onActivity { activity ->
                assertEquals("capture did not publish completion: $completionStatus", "Status: Capture stopped.", completionStatus)
                val rate = find(activity.window.decorView) {
                    it is TextView && if (retryAfterReconnectExhaustion) {
                        it.text.toString().startsWith("Encoded payload average: ")
                    } else {
                        it.text.toString().matches(Regex("Encoded payload average: [0-9]+ kbps"))
                    }
                } as TextView
                instrumentation.sendStatus(1, Bundle().apply { putString("encodedPayload", rate.text.toString()) })
                if (testLatencyProbe) {
                    val timing = LabStatus.copyableEvidence().lineSequence()
                        .first { it.startsWith("Send intervals under 10 ms:") }
                    assertTrue("send timing was not retained", timing.matches(Regex("Send intervals under 10 ms: [0-9]+ of [0-9]+")))
                    instrumentation.sendStatus(1, Bundle().apply { putString("sendTiming", timing) })
                }
            }
        }
    }

    /** Stops a capture left by an earlier test; false when it does not stop within ten seconds. */
    private fun stopLeftoverCapture(scenario: ActivityScenario<LabActivity>): Boolean {
        var busy = false
        scenario.onActivity { busy = !LabStatus.captureAdmission.canBegin() }
        if (!busy) return true
        scenario.onActivity { activity ->
            find(activity.window.decorView) { it is Button && it.text.toString() == "Stop capture" }.performClick()
        }
        val deadline = SystemClock.elapsedRealtime() + 10_000
        while (SystemClock.elapsedRealtime() < deadline) {
            scenario.onActivity { busy = !LabStatus.captureAdmission.canBegin() }
            if (!busy) return true
            SystemClock.sleep(100)
        }
        return false
    }

    private fun clickNode(automation: android.app.UiAutomation, text: String): Boolean {
        val deadline = SystemClock.elapsedRealtime() + 40_000
        while (SystemClock.elapsedRealtime() < deadline) {
            val root = automation.rootInActiveWindow
            val node = root?.findAccessibilityNodeInfosByText(text)?.firstOrNull()
            if (node != null) {
                var target: AccessibilityNodeInfo? = node
                while (target != null && !target.isClickable) target = target.parent
                if (target?.performAction(AccessibilityNodeInfo.ACTION_CLICK) == true) return true
            }
            SystemClock.sleep(100)
        }
        return false
    }

    private fun clickNodeById(automation: android.app.UiAutomation, id: String): Boolean {
        val deadline = SystemClock.elapsedRealtime() + 10_000
        while (SystemClock.elapsedRealtime() < deadline) {
            val node = automation.rootInActiveWindow?.findAccessibilityNodeInfosByViewId(id)?.firstOrNull()
            if (node != null && node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) return true
            SystemClock.sleep(100)
        }
        return false
    }

    private fun find(view: View, predicate: (View) -> Boolean): View {
        if (predicate(view)) return view
        if (view is ViewGroup) for (index in 0 until view.childCount) {
            val found = runCatching { find(view.getChildAt(index), predicate) }.getOrNull()
            if (found != null) return found
        }
        error("view not found")
    }

    private fun containsStatus(view: View, prefix: String): Boolean =
        runCatching { find(view) { it is TextView && it.text.toString().startsWith(prefix) } }.isSuccess
}
