package com.sonimesh.opusspike

/** Product entry; the existing activity still owns consent and service commands. */
class SharingActivity : LabActivity() {
    override val everydayUi = true

    companion object {
        const val ACTION_SHOW_SHARING = "com.sonimesh.opusspike.SHOW_SHARING"
    }
}
