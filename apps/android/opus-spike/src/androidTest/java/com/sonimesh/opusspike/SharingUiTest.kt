package com.sonimesh.opusspike

import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.PatternMatcher
import android.provider.Settings
import android.text.Editable
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.view.inspector.WindowInspector
import android.widget.Button
import android.widget.Switch
import android.widget.TextView
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import com.sonimesh.sender.encoder.OpusBitrate
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test

class SharingUiTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private fun invitation(host: String = "192.168.1.7") = "SONIMESH-LAB1:39094:${labHex(labInvitation("AB".repeat(32), host))}"

    @Before fun reset() {
        instrumentation.targetContext.getSharedPreferences("SharingActivity", Context.MODE_PRIVATE).edit().clear().commit()
        instrumentation.runOnMainSync {
            LabStatus.captureAdmission.launchFailed()
            LabStatus.serviceFinished()
            LabStatus.publish("Idle")
        }
    }

    @After fun cleanup() = reset()

    @Test fun firstLaunchShowsOneConnectionFlowWithoutLabControls() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                assertTrue(visibleText(activity, "Connect computer"))
                assertFalse(visibleText(activity, "Start paired UDP capture"))
                assertFalse(visibleText(activity, "Sender gain: 100%"))
                assertTrue(LabStatus.captureAdmission.canBegin())
            }
        }
    }

    @Test fun scanImportsDestinationWithoutStartingAndSurvivesRecreation() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation(), startAfterScan = true)
                assertTrue(visibleText(activity, "Ready to share"))
                assertTrue(visibleText(activity, "Computer · 192.168.1.7"))
                assertTrue(visibleText(activity, "Start sharing"))
                assertTrue(LabStatus.captureAdmission.canBegin())
            }
            scenario.recreate()
            scenario.onActivity { activity ->
                assertTrue(visibleText(activity, "Computer · 192.168.1.7"))
                assertTrue(LabStatus.captureAdmission.canBegin())
            }
        }
    }

    @Test fun tappingTargetAddressCopiesIt() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation("192.168.1.7"))
                val target = views(activity.window.decorView).filterIsInstance<TextView>()
                    .first { it.isShown && it.text.toString() == "Computer · 192.168.1.7" }
                assertTrue(target.performClick())
                val clip = requireNotNull(activity.getSystemService(ClipboardManager::class.java).primaryClip)
                assertEquals("192.168.1.7", clip.getItemAt(0).coerceToText(activity).toString())
            }
        }
    }

    @Test fun forgettingComputerClearsTheSavedInvitation() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation("192.168.1.7"))
                assertTrue(visibleText(activity, "Computer · 192.168.1.7"))
                findButton(activity, "Forget computer").performClick()
                assertFalse(visibleText(activity, "Computer · 192.168.1.7"))
                assertTrue(visibleText(activity, "Connect computer"))
                assertNull(
                    instrumentation.targetContext.getSharedPreferences("SharingActivity", Context.MODE_PRIVATE)
                        .getString("sharingInvitation", null),
                )
            }
        }
    }

    @Test fun shareIntentImportsWithoutStarting() {
        val intent = Intent(instrumentation.targetContext, SharingActivity::class.java).apply {
            action = Intent.ACTION_SEND
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, invitation())
        }
        ActivityScenario.launch<SharingActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                assertTrue(visibleText(activity, "Ready to share"))
                assertTrue(LabStatus.captureAdmission.canBegin())
            }
        }
    }

    @Test fun replacingAnActiveOrPendingDestinationIsRejected() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                LabStatus.serviceStarted(LabCaptureUsage.All, OpusBitrate.STANDARD, LabTransport.PairedUdp, destination = "192.168.1.7")
                LabStatus.publish("Capturing audio and sending to desktop.")
                activity.applyScannedInvitation(invitation("192.168.1.8"))
                assertTrue(visibleText(activity, "Computer · 192.168.1.7"))
                assertFalse(visibleText(activity, "Computer · 192.168.1.8"))
                assertTrue(visibleText(activity, "Stop sharing"))
                LabStatus.serviceFinished()
                LabStatus.publish("Capture stopped.")
                assertTrue(visibleText(activity, "Sharing ended"))
                assertTrue(visibleText(activity, "Start sharing"))
            }
        }
    }

    @Test fun malformedInvitationDoesNotDiscardValidTarget() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                activity.applyScannedInvitation("bad invite")
                assertTrue(visibleText(activity, "Sharing needs attention"))
                assertTrue(visibleText(activity, "Computer · 192.168.1.7"))
                assertTrue(LabStatus.captureAdmission.canBegin())
            }
        }
    }

    @Test fun unchangedStatusDoesNotRewriteTheLiveHeading() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                LabStatus.serviceStarted(LabCaptureUsage.All, OpusBitrate.STANDARD, LabTransport.PairedUdp, destination = "192.168.1.7")
                LabStatus.publish("Capturing audio and sending to desktop.")
                val heading = views(activity.window.decorView).filterIsInstance<TextView>()
                    .first { it.isShown && it.isAccessibilityHeading }
                var textChanges = 0
                val watcher = object : TextWatcher {
                    override fun beforeTextChanged(text: CharSequence?, start: Int, count: Int, after: Int) = Unit
                    override fun onTextChanged(text: CharSequence?, start: Int, before: Int, count: Int) { textChanges += 1 }
                    override fun afterTextChanged(text: Editable?) = Unit
                }
                heading.addTextChangedListener(watcher)
                try {
                    repeat(3) {
                        LabStatus.publish("Capturing audio and sending to desktop.")
                        LabStatus.publishSenderGain(60)
                    }
                    assertEquals(0, textChanges)
                    LabStatus.publish("Desktop connection lost.")
                    assertEquals(activity.getString(R.string.reconnecting_title), heading.text.toString())
                    assertEquals(1, textChanges)
                } finally { heading.removeTextChangedListener(watcher) }
            }
        }
    }

    @Test fun stoppingHidesMuteActionsAndShowsTheStopInProgress() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                LabStatus.serviceStarted(LabCaptureUsage.All, OpusBitrate.STANDARD, LabTransport.PairedUdp, destination = "192.168.1.7")
                LabStatus.publish("Capturing audio and sending to desktop.")
                assertTrue(visibleText(activity, activity.getString(R.string.mute_sender)))
                LabStatus.publishSenderMuted(true)
                assertTrue(visibleText(activity, activity.getString(R.string.sender_muted)))
                assertTrue(visibleText(activity, activity.getString(R.string.unmute_sender)))
                assertFalse(visibleText(activity, activity.getString(R.string.mute_sender)))
                LabStatus.publish("Stopping capture")
                assertFalse(visibleText(activity, activity.getString(R.string.sender_muted)))
                assertFalse(visibleText(activity, activity.getString(R.string.unmute_sender)))
                assertFalse(visibleText(activity, activity.getString(R.string.mute_sender)))
                assertFalse(findButton(activity, activity.getString(R.string.stopping_action)).isEnabled)
                LabStatus.serviceFinished()
                LabStatus.publish("Capture stopped.")
                assertTrue(visibleText(activity, activity.getString(R.string.ended_title)))
                assertFalse(visibleText(activity, activity.getString(R.string.sender_muted)))
                assertFalse(visibleText(activity, activity.getString(R.string.mute_sender)))
            }
        }
    }

    @Test fun sharingOffersMuteToggleAndFollowsSenderMuteState() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                LabStatus.serviceStarted(LabCaptureUsage.All, OpusBitrate.STANDARD, LabTransport.PairedUdp, destination = "192.168.1.7")
                LabStatus.publish("Capturing audio and sending to desktop.")
                assertTrue(visibleText(activity, activity.getString(R.string.mute_sender)))
                assertFalse(visibleText(activity, activity.getString(R.string.unmute_sender)))
                LabStatus.publishSenderMuted(true)
                assertTrue(visibleText(activity, activity.getString(R.string.unmute_sender)))
                assertFalse(visibleText(activity, activity.getString(R.string.mute_sender)))
                LabStatus.publishSenderMuted(false)
                assertTrue(visibleText(activity, activity.getString(R.string.mute_sender)))
                assertFalse(visibleText(activity, activity.getString(R.string.unmute_sender)))
            }
        }
    }

    @Test fun permissionCancellationNeverAdmitsASecondSessionEarly() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                assertTrue(LabStatus.captureAdmission.begin(needsPermission = false, needsNotification = false))
                LabStatus.publish("Idle")
                findButton(activity, "Cancel sharing").performClick()
                assertFalse(LabStatus.captureAdmission.canBegin())
                assertFalse(LabStatus.captureAdmission.projectionResult(true))
                LabStatus.publish("Capture start cancelled.")
                assertTrue(visibleText(activity, "Start sharing"))
                assertTrue(LabStatus.captureAdmission.canBegin())
            }
        }
    }

    @Test fun openHelpTracksSessionChangesAndSavesPhonePlaybackOnlyWhenIdle() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                LabStatus.serviceStarted(LabCaptureUsage.All, OpusBitrate.STANDARD, LabTransport.PairedUdp, destination = "192.168.1.7")
                LabStatus.publish("Capturing audio and sending to desktop.")
                findButton(activity, activity.getString(R.string.help_action)).performClick()
                val dialogRoot = WindowInspector.getGlobalWindowViews().first { root ->
                    views(root).any { it is Switch && it.text.toString() == activity.getString(R.string.phone_audio) }
                }
                val toggle = views(dialogRoot).filterIsInstance<Switch>().first()
                assertFalse(toggle.isEnabled)
                assertFalse(toggle.isChecked)
                LabStatus.serviceFinished()
                LabStatus.publish("Capture stopped.")
                assertTrue(toggle.isEnabled)
                toggle.performClick()
                assertTrue(toggle.isChecked)
                assertTrue(activity.getSharedPreferences("SharingActivity", Context.MODE_PRIVATE).getBoolean("labPhoneAudio", false))
                assertTrue(LabStatus.captureAdmission.canBegin())
                assertNull(LabStatus.captureUsage)
                assertTrue(LabStatus.captureAdmission.begin(needsPermission = false, needsNotification = false))
                LabStatus.publish("Idle")
                assertFalse(toggle.isEnabled)
                assertTrue(toggle.isChecked)
                LabStatus.captureAdmission.launchFailed()
                LabStatus.publish("Capture start cancelled.")
                assertTrue(toggle.isEnabled)
                assertTrue(toggle.isChecked)
                views(dialogRoot).filterIsInstance<Button>().first { it.text.toString() == activity.getString(R.string.close) }.performClick()
            }
        }
    }

    @Test fun completeInvitationIsRequiredForEverydaySharing() {
        assertNotNull(parseSharingInvitation(invitation()))
        assertNull(parseSharingInvitation(labHex(labInvitation("AB".repeat(32), "192.168.1.7"))))
        assertNull(parseSharingInvitation(invitation("127.0.0.1")))
        assertNull(parseSharingInvitation("SONIMESH-LAB1:0:00"))
    }

    @Test fun permissionFailureOffersSettingsWithoutStartingCapture() {
        val filter = IntentFilter(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
            addDataScheme("package")
            addDataSchemeSpecificPart(instrumentation.targetContext.packageName, PatternMatcher.PATTERN_LITERAL)
        }
        val monitor = instrumentation.addMonitor(filter, Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null), true)
        try {
            ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
                scenario.onActivity { activity ->
                    activity.applyScannedInvitation(invitation())
                    LabStatus.publish("Microphone permission is required for playback capture.")
                    findButton(activity, activity.getString(R.string.open_app_settings)).performClick()
                    assertEquals(1, monitor.hits)
                    assertTrue(LabStatus.captureAdmission.canBegin())
                    assertNull(LabStatus.captureUsage)
                    assertTrue(visibleText(activity, activity.getString(R.string.start_sharing)))
                    LabStatus.publish("Screen capture consent was not granted.")
                    assertFalse(visibleText(activity, activity.getString(R.string.open_app_settings)))
                }
            }
        } finally { instrumentation.removeMonitor(monitor) }
    }

    @Test fun settingsRecoveryDisappearsWhilePermissionAdmissionIsBusy() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                LabStatus.publish("Microphone permission is required for playback capture.")
                assertTrue(visibleText(activity, activity.getString(R.string.open_app_settings)))
                assertTrue(LabStatus.captureAdmission.begin(needsPermission = true, needsNotification = false))
                LabStatus.publish("Microphone permission is required for playback capture.")
                assertFalse(visibleText(activity, activity.getString(R.string.open_app_settings)))
                assertTrue(visibleText(activity, activity.getString(R.string.cancel_sharing)))
            }
        }
    }

    @Test fun returningToSharingRechecksPermissionWithoutStartingCapture() {
        val granted = instrumentation.targetContext.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                LabStatus.publish("Microphone permission is required for playback capture.")
            }
            scenario.moveToState(Lifecycle.State.CREATED)
            scenario.moveToState(Lifecycle.State.RESUMED)
            scenario.onActivity { activity ->
                assertTrue(visibleText(activity, activity.getString(if (granted) R.string.ready_title else R.string.attention_title)))
                assertEquals(!granted, visibleText(activity, activity.getString(R.string.open_app_settings)))
                assertTrue(LabStatus.captureAdmission.canBegin())
                assertNull(LabStatus.captureUsage)
                LabStatus.publish("Desktop connection failed.")
            }
            scenario.moveToState(Lifecycle.State.CREATED)
            scenario.moveToState(Lifecycle.State.RESUMED)
            scenario.onActivity { activity ->
                assertTrue(visibleText(activity, activity.getString(R.string.attention_title)))
                assertFalse(visibleText(activity, activity.getString(R.string.open_app_settings)))
            }
        }
    }

    private fun visibleText(activity: SharingActivity, text: String) = views(activity.window.decorView).any {
        it is TextView && it.isShown && it.text.toString() == text
    }
    private fun findButton(activity: SharingActivity, text: String) = views(activity.window.decorView).filterIsInstance<Button>()
        .first { it.isShown && it.text.toString() == text }
    private fun views(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (i in 0 until view.childCount) yieldAll(views(view.getChildAt(i)))
    }
}
