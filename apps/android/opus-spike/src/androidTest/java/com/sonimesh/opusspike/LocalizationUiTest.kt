package com.sonimesh.opusspike

import android.app.LocaleManager
import android.content.Context
import android.os.Build
import android.os.LocaleList
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test

class LocalizationUiTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context get() = instrumentation.targetContext
    private val locales = listOf("zh-Hans", "zh-Hant", "ja", "ko", "es", "pt-BR")
    private fun invitation() = "SONIMESH-LAB1:39094:${labHex(labInvitation("AB".repeat(32), "192.168.1.7"))}"

    @Before fun reset() {
        instrumentation.runOnMainSync {
            LabStatus.captureAdmission.launchFailed()
            LabStatus.serviceFinished()
            LabStatus.publish("Idle")
        }
        context.getSharedPreferences("SharingActivity", Context.MODE_PRIVATE).edit().clear().commit()
        selectLanguage("en")
    }

    @After fun cleanup() = reset()

    @Test fun allLanguagesKeepInvitationAdmissionAndTranslateErrors() {
        for (tag in locales) {
            selectLanguage(tag)
            ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
                awaitLanguage(scenario, tag)
                scenario.onActivity { activity ->
                    activity.applyScannedInvitation(invitation())
                    assertVisible(activity, R.string.ready_title)
                    assertVisible(activity, R.string.start_sharing)
                    assertNotEquals("Start sharing", activity.getString(R.string.start_sharing))
                    assertTrue(LabStatus.captureAdmission.canBegin())
                    activity.applyScannedInvitation("invalid")
                    assertVisible(activity, R.string.attention_title)
                    assertVisible(activity, R.string.invalid_invitation)
                    assertTrue(texts(activity).contains(activity.getString(R.string.target_address, "192.168.1.7")))
                    assertTrue(LabStatus.captureAdmission.canBegin())
                }
                scenario.recreate()
                scenario.onActivity { activity ->
                    assertTrue(texts(activity).contains(activity.getString(R.string.target_address, "192.168.1.7")))
                    assertTrue(LabStatus.captureAdmission.canBegin())
                }
            }
        }
    }

    @Test fun changingLanguageWithConsentPendingKeepsOneAdmissionAndDestination() {
        ActivityScenario.launch(SharingActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.applyScannedInvitation(invitation())
                assertTrue(LabStatus.captureAdmission.begin(needsPermission = false, needsNotification = false))
                LabStatus.publish("Idle")
                assertVisible(activity, R.string.authorizing_title)
            }
            selectLanguage("ja")
            if (Build.VERSION.SDK_INT < 33) scenario.recreate()
            awaitLanguage(scenario, "ja")
            scenario.onActivity { activity ->
                assertVisible(activity, R.string.authorizing_title)
                assertFalse(LabStatus.captureAdmission.canBegin())
                assertFalse(LabStatus.captureAdmission.begin(needsPermission = false, needsNotification = false))
                LabStatus.captureAdmission.projectionResult(false)
                LabStatus.publish("Screen capture consent was not granted.")
                assertTrue(LabStatus.captureAdmission.canBegin())
                assertVisible(activity, R.string.start_sharing)
                assertTrue(texts(activity).contains(activity.getString(R.string.target_address, "192.168.1.7")))
            }
        }
    }

    private fun selectLanguage(tag: String) {
        instrumentation.runOnMainSync {
            if (Build.VERSION.SDK_INT >= 33) context.getSystemService(LocaleManager::class.java).applicationLocales = LocaleList.forLanguageTags(tag)
            else context.getSharedPreferences("language", Context.MODE_PRIVATE).edit().putString("tag", tag).commit()
        }
        instrumentation.waitForIdleSync()
    }

    private fun awaitLanguage(scenario: ActivityScenario<SharingActivity>, tag: String) {
        repeat(100) {
            var actual = ""
            scenario.onActivity { actual = it.resources.configuration.locales[0].toLanguageTag() }
            if (actual == tag) return
            Thread.sleep(50)
        }
        fail("App language did not change to $tag")
    }

    private fun assertVisible(activity: SharingActivity, id: Int) = assertTrue(activity.getString(id), texts(activity).contains(activity.getString(id)))
    private fun texts(activity: SharingActivity) = views(activity.window.decorView).filterIsInstance<TextView>().filter { it.isShown }.map { it.text.toString() }.toList()
    private fun views(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (i in 0 until view.childCount) yieldAll(views(view.getChildAt(i)))
    }
}
