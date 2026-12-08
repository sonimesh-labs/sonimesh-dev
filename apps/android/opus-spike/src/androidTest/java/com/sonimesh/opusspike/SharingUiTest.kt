package com.sonimesh.opusspike

import android.content.Context
import android.content.Intent
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.TextView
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

    @Test fun completeInvitationIsRequiredForEverydaySharing() {
        assertNotNull(parseSharingInvitation(invitation()))
        assertNull(parseSharingInvitation(labHex(labInvitation("AB".repeat(32), "192.168.1.7"))))
        assertNull(parseSharingInvitation(invitation("127.0.0.1")))
        assertNull(parseSharingInvitation("SONIMESH-LAB1:0:00"))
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
