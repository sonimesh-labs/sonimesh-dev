package com.sonimesh.opusspike

import android.content.Context
import android.os.Bundle
import com.google.zxing.client.android.Intents
import com.journeyapps.barcodescanner.CaptureActivity

class InvitationScannerActivity : CaptureActivity() {
    override fun attachBaseContext(base: Context) = super.attachBaseContext(AppLanguage.wrap(base))

    override fun onCreate(savedInstanceState: Bundle?) {
        intent.putExtra(Intents.Scan.PROMPT_MESSAGE, getString(R.string.scan_prompt))
        super.onCreate(savedInstanceState)
    }
}
