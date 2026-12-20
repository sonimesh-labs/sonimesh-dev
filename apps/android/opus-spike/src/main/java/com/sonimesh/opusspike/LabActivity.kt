package com.sonimesh.opusspike

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.method.DigitsKeyListener
import android.view.WindowInsets
import android.widget.ArrayAdapter
import android.widget.AdapterView
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Spinner
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import android.view.View
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import com.sonimesh.sender.encoder.OpusBitrate
import com.sonimesh.sender.protocol.PairingQr
import com.journeyapps.barcodescanner.ScanOptions

@Suppress("DEPRECATION")
open class LabActivity : Activity() {
    override fun attachBaseContext(base: android.content.Context) { super.attachBaseContext(AppLanguage.wrap(base)) }
    protected open val everydayUi = false
    private lateinit var sharingView: SharingView
    private lateinit var developerView: ScrollView
    private var showingTools = false
    private var sharingMessage = "Idle"
    private var sharingSignal: LabSignalState? = null
    private var sharingMuted = false
    private var sharingGain: Int? = null
    private var activeDestination: String? = null
    private var stoppingSharing = false
    private var sharingInvitation: SharingInvitation? = null
    private var toolsBackCallback: OnBackInvokedCallback? = null
    private data class TestToneFormat(val sampleRate: Int, val channelMask: Int, val channels: Int)

    private val testToneFormats = listOf(
        TestToneFormat(48_000, AudioFormat.CHANNEL_OUT_STEREO, 2),
        TestToneFormat(44_100, AudioFormat.CHANNEL_OUT_STEREO, 2),
        TestToneFormat(48_000, AudioFormat.CHANNEL_OUT_MONO, 1),
        TestToneFormat(44_100, AudioFormat.CHANNEL_OUT_MONO, 1),
    )
    private var tone: AudioTrack? = null
    private var latencyProbe: AudioTrack? = null
    private val probeHandler = Handler(Looper.getMainLooper())
    private var probeTimeout: Runnable? = null
    private var udpMode = false
    private var pairedMode = false
    private var pendingAddress = DEFAULT_LAB_ADDRESS
    private var pendingMediaPort = DEFAULT_LAB_MEDIA_PORT
    private var pendingPin = ""
    private var pendingHost = "127.0.0.1"
    private var pendingControlPort = DEFAULT_LAB_CONTROL_PORT
    private var pendingUsage = LabCaptureUsage.All
    private var pendingBitrate = OpusBitrate.STANDARD
    private var pendingPhoneAudio = false
    private var importedInvitation: ByteArray? = null
    private var pendingInvitation: ByteArray? = null
    private var importedPin = ""
    private var importedHost = ""
    private var importedControlPort = DEFAULT_LAB_CONTROL_PORT
    private lateinit var address: EditText
    private lateinit var mediaPort: EditText
    private lateinit var invitation: EditText
    private lateinit var pin: EditText
    private lateinit var host: EditText
    private lateinit var controlPort: EditText
    private lateinit var status: TextView
    private lateinit var setupFeedback: TextView
    private var setupMessage = ""
    private lateinit var signal: TextView
    private lateinit var duration: TextView
    private lateinit var senderQueueDrops: TextView
    private lateinit var sentPackets: TextView
    private lateinit var senderInterval: TextView
    private lateinit var encoderRate: TextView
    private lateinit var sessionConfig: TextView
    private lateinit var usage: Spinner
    private lateinit var bitrate: Spinner
    private lateinit var phoneAudioSwitch: Switch
    private lateinit var phoneAudioStatus: TextView
    private lateinit var muteSwitch: Switch
    private lateinit var gainSlider: SeekBar
    private lateinit var gainLabel: TextView
    private lateinit var clipping: TextView
    private lateinit var clippingInterval: TextView
    private lateinit var resetGainButton: Button
    private lateinit var invitationUsesUdpAddress: Switch
    private lateinit var toneButton: Button
    private lateinit var probeButton: Button
    private lateinit var retryButton: Button
    private lateinit var retryHint: TextView
    private var updatingMute = false
    private var adjustingGain = false
    private var observedCapture = false
    private val muteObserver: (Boolean?) -> Unit = { muted ->
        updatingMute = true
        muteSwitch.isEnabled = muted != null
        muteSwitch.isChecked = muted == true
        updatingMute = false
        sharingMuted = muted == true
        renderSharing()
    }
    private val gainObserver: (Int?) -> Unit = { gain ->
        sharingGain = gain
        gainSlider.isEnabled = gain != null
        resetGainButton.isEnabled = gain != null
        if (!adjustingGain || gain == null) gainLabel.text = getString(R.string.sender_gain_value, gain?.let { localizedPercent(it) } ?: "—")
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && (!adjustingGain || gain == null)) {
            gainSlider.stateDescription = gain?.let { localizedPercent(it) } ?: getString(R.string.status_unavailable)
        }
        if (gain != null && !adjustingGain) gainSlider.progress = gain / 5
        renderSharing()
    }
    private val clippingObserver: (Long?) -> Unit = { count ->
        clipping.text = when (count) {
            null -> getString(R.string.text_frames_clipped_by_sender_gain_25b74)
            0L -> getString(R.string.text_frames_clipped_by_sender_gain_0_c60b3)
            else -> getString(R.string.clipped_frames, localizedNumber(count))
        }
    }
    private val clippingIntervalObserver: (ClippingInterval?) -> Unit = { interval ->
        clippingInterval.text = getString(R.string.clipped_interval, interval?.let { localizedNumber(it.clipped) } ?: "—", interval?.let { localizedNumber(it.accepted) } ?: "—")
    }
    private val phoneAudioObserver: (LabPhoneAudioStatus?) -> Unit = { status ->
        phoneAudioStatus.text = phoneAudioText(status)
    }
    private val statusObserver: (String) -> Unit = {
        val capturing = LabStatus.captureUsage != null
        if (observedCapture && !capturing) {
            stopTone()
            stopLatencyProbe()
            toneButton.text = getString(R.string.text_start_test_tone_2a9bc)
        }
        observedCapture = capturing
        status.text = getString(R.string.lab_status, labText(it))
        sharingMessage = it
        if (LabStatus.captureAdmission.canBegin()) stoppingSharing = false
        updateRetryButton()
        renderSharing()
    }
    private val signalObserver: (LabSignalState?) -> Unit = { state ->
        signal.text = getString(R.string.capture_signal_value, state?.let { labText(it.label) } ?: "—")
        sharingSignal = state
        renderSharing()
    }
    private val durationObserver: (Long?) -> Unit = { seconds ->
        duration.text = getString(R.string.capture_duration_value, seconds?.let { getString(R.string.seconds_value, localizedNumber(it)) } ?: "—")
    }
    private val dropsObserver: (Long?) -> Unit = { count ->
        senderQueueDrops.text = if (count == null) getString(R.string.text_sender_queue_drops_bc7f8) else getString(R.string.sender_queue_drops_value, localizedNumber(count))
    }
    private val rateObserver: (Long?) -> Unit = { rate ->
        encoderRate.text = if (rate == null) getString(R.string.text_encoded_payload_average_70cfb) else getString(R.string.encoder_rate_value, localizedNumber(rate))
    }
    private val sentPacketsObserver: (Long?) -> Unit = { count ->
        sentPackets.text = if (count == null) getString(R.string.text_media_packets_sent_cf2c0) else getString(R.string.sent_packets_value, localizedNumber(count))
    }
    private val senderIntervalObserver: (SenderInterval?) -> Unit = { interval ->
        senderInterval.text = getString(R.string.sender_interval_value, interval?.let { localizedNumber(it.packets) } ?: "—", interval?.let { localizedNumber(it.millis) } ?: "—")
    }
    private val sessionObserver: (LabSessionConfig?) -> Unit = { config ->
        activeDestination = config?.destination
        sessionConfig.text = if (config == null) getString(R.string.text_session_request_54049) else
            getString(R.string.session_config_value, labText(config.usage.label), localizedNumber(config.bitrate.bitsPerSecond / 1_000), labText(config.transport.label), config.udpPort?.toString() ?: "—", labText(if (config.phoneAudio) "keep playing on this phone" else "off"))
        renderSharing()
    }
    private val labPreferences by lazy { getPreferences(MODE_PRIVATE) }

    override fun onCreate(savedInstanceState: Bundle?) {
        if (everydayUi) {
            val dark = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
            setTheme(if (dark) android.R.style.Theme_Material_NoActionBar else android.R.style.Theme_Material_Light_NoActionBar)
        }
        super.onCreate(savedInstanceState)
        stoppingSharing = savedInstanceState?.getBoolean("stoppingSharing") == true
        sharingInvitation = labPreferences.getString("sharingInvitation", null)?.let { parseSharingInvitation(it) }
        val savedInvitation = savedInstanceState?.getString("importedInvitation")
            ?: labPreferences.getString(PREF_INVITATION, null)
        tone = lastNonConfigurationInstance as? AudioTrack
        udpMode = savedInstanceState?.getBoolean("udpMode") ?: false
        pairedMode = savedInstanceState?.getBoolean("pairedMode") ?: false
        pendingAddress = savedInstanceState?.getString("pendingAddress") ?: DEFAULT_LAB_ADDRESS
        pendingMediaPort = savedInstanceState?.getInt("pendingMediaPort", DEFAULT_LAB_MEDIA_PORT) ?: DEFAULT_LAB_MEDIA_PORT
        pendingPin = savedInstanceState?.getString("pendingPin") ?: ""
        pendingHost = savedInstanceState?.getString("pendingHost") ?: "127.0.0.1"
        pendingControlPort = savedInstanceState?.getInt("pendingControlPort", DEFAULT_LAB_CONTROL_PORT) ?: DEFAULT_LAB_CONTROL_PORT
        pendingInvitation = if (LabStatus.captureAdmission.canBegin()) null
            else savedInstanceState?.getByteArray("pendingInvitation")?.copyOf()
        pendingUsage = LabCaptureUsage.fromValue(savedInstanceState?.getString("pendingUsage"))
        val defaultBitrate = OpusBitrate.STANDARD.bitsPerSecond
        pendingBitrate = OpusBitrate.fromBitsPerSecond(savedInstanceState?.getInt("pendingBitrate", defaultBitrate) ?: defaultBitrate)
        pendingPhoneAudio = savedInstanceState?.getBoolean("phoneAudio")
            ?: labPreferences.getBoolean(PREF_PHONE_AUDIO, false)
        savedInvitation?.let { encoded ->
            runCatching { labHexToBytes(encoded) }.onSuccess { bytes ->
                try {
                    val decoded = PairingQr.decode(bytes)
                    try {
                        importedInvitation = bytes
                        importedPin = labHex(decoded.desktopTlsSpki)
                        importedHost = decoded.controlHost
                        importedControlPort = decoded.controlPort
                    } finally {
                        decoded.pairingId.fill(0)
                        decoded.pairingSecret.fill(0)
                        decoded.desktopTlsSpki.fill(0)
                    }
                } catch (_: IllegalArgumentException) {
                    bytes.fill(0)
                }
            }
        }
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(WindowInsets.Type.systemBars())
                view.setPadding(24 + bars.left, 24 + bars.top, 24 + bars.right, 24 + bars.bottom)
                insets
            }
        }
        layout.addView(TextView(this).apply {
            text = getString(R.string.text_audio_lab_start_the_desktop_listener_first_23383)
        })
        status = TextView(this).apply { accessibilityLiveRegion = android.view.View.ACCESSIBILITY_LIVE_REGION_POLITE }
        layout.addView(Button(this).apply {
            setText(R.string.language)
            setOnClickListener { AppLanguage.choose(this@LabActivity, LabStatus.captureAdmission.canBegin()) }
        })
        layout.addView(status)
        setupFeedback = TextView(this).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            setupMessage = savedInstanceState?.getString("setupMessage").orEmpty()
            text = if (setupMessage.isEmpty()) "" else getString(R.string.lab_next_setup, labText(setupMessage))
        }
        layout.addView(setupFeedback)
        layout.addView(Button(this).apply {
            text = getString(R.string.text_start_paired_udp_capture_66f01)
            setOnClickListener { startCapture(true, paired = true) }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_stop_capture_ec1b8)
            setOnClickListener {
                if (LabStatus.captureAdmission.cancelPending()) {
                    clearPendingInvitation()
                    LabStatus.publish("Capture start cancelled. Close the permission or screen-capture dialog before retrying.")
                } else if (!LabStatus.captureAdmission.canBegin()) {
                    startService(Intent(this@LabActivity, LabCaptureService::class.java).setAction("stop"))
                } else {
                    LabStatus.publish("Capture service is not running.")
                }
            }
        })
        muteSwitch = Switch(this).apply {
            text = getString(R.string.mute_sender)
            isEnabled = false
            isSaveEnabled = false
            setOnCheckedChangeListener { _, checked ->
                if (!updatingMute) {
                    startService(Intent(this@LabActivity, LabCaptureService::class.java)
                        .setAction(LabCaptureService.ACTION_SET_MUTED)
                        .putExtra(LabCaptureService.EXTRA_MUTED, checked))
                }
            }
        }
        layout.addView(muteSwitch)
        layout.addView(TextView(this).apply {
            text = getString(R.string.text_already_buffered_audio_may_continue_briefly_after_a424c)
        })
        gainLabel = TextView(this)
        layout.addView(gainLabel)
        gainSlider = SeekBar(this).apply {
            contentDescription = getString(R.string.text_sender_gain_112b1)
            max = MAX_SENDER_GAIN / 5
            isEnabled = false
            isSaveEnabled = false
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(seekBar: SeekBar, progress: Int, fromUser: Boolean) {
                    if (fromUser) {
                        gainLabel.text = getString(R.string.sender_gain_value, localizedPercent(progress * 5))
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                            gainSlider.stateDescription = localizedPercent(progress * 5)
                        }
                        startService(Intent(this@LabActivity, LabCaptureService::class.java)
                            .setAction(LabCaptureService.ACTION_SET_GAIN)
                            .putExtra(LabCaptureService.EXTRA_GAIN, progress * 5))
                    }
                }
                override fun onStartTrackingTouch(seekBar: SeekBar) { adjustingGain = true }
                override fun onStopTrackingTouch(seekBar: SeekBar) { adjustingGain = false }
            })
        }
        layout.addView(gainSlider)
        resetGainButton = Button(this).apply {
            text = getString(R.string.text_reset_sender_gain_to_100_b3272)
            isEnabled = false
            setOnClickListener {
                startService(Intent(this@LabActivity, LabCaptureService::class.java)
                    .setAction(LabCaptureService.ACTION_SET_GAIN)
                    .putExtra(LabCaptureService.EXTRA_GAIN, DEFAULT_SENDER_GAIN))
            }
        }
        layout.addView(resetGainButton)
        layout.addView(TextView(this).apply {
            text = getString(R.string.text_boosting_above_100_may_cause_clipping_buffered_90cf5)
        })
        clipping = TextView(this)
        layout.addView(clipping)
        clippingInterval = TextView(this)
        layout.addView(clippingInterval)
        toneButton = Button(this).apply {
            text = if (tone == null) getString(R.string.text_start_test_tone_2a9bc) else getString(R.string.text_stop_test_tone_f70a9)
            setOnClickListener {
                toggleTone()
                text = if (tone == null) getString(R.string.text_start_test_tone_2a9bc) else getString(R.string.text_stop_test_tone_f70a9)
            }
        }
        layout.addView(toneButton)
        probeButton = Button(this).apply {
            text = getString(R.string.text_play_latency_probe_06f7f)
            setOnClickListener { toggleLatencyProbe() }
        }
        layout.addView(probeButton)
        retryButton = Button(this).apply {
            text = getString(R.string.text_retry_capture_with_current_setup_557aa)
            visibility = View.GONE
            setOnClickListener {
                when (LabStatus.retryTransport) {
                    LabTransport.Adb -> startCapture(false)
                    LabTransport.Udp -> startCapture(true)
                    LabTransport.PairedUdp -> startCapture(true, paired = true)
                    null -> updateRetryButton()
                }
            }
        }
        layout.addView(retryButton)
        retryHint = TextView(this).apply { visibility = View.GONE }
        layout.addView(retryHint)
        signal = TextView(this)
        layout.addView(signal)
        phoneAudioStatus = TextView(this).apply { accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE }
        layout.addView(phoneAudioStatus)
        duration = TextView(this)
        layout.addView(duration)
        senderQueueDrops = TextView(this)
        layout.addView(senderQueueDrops)
        sentPackets = TextView(this)
        layout.addView(sentPackets)
        senderInterval = TextView(this)
        layout.addView(senderInterval)
        layout.addView(TextView(this).apply { text = getString(R.string.text_local_sends_do_not_confirm_desktop_receipt_4e106) })
        encoderRate = TextView(this)
        layout.addView(encoderRate)
        sessionConfig = TextView(this)
        layout.addView(sessionConfig)
        layout.addView(Button(this).apply {
            text = getString(R.string.text_copy_lab_evidence_26f4a)
            setOnClickListener { copyLabEvidence() }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_share_lab_evidence_56645)
            setOnClickListener { shareLabEvidence() }
        })
        layout.addView(TextView(this).apply { text = getString(R.string.text_playback_usage_for_the_next_capture_6452c) })
        usage = Spinner(this).apply {
            contentDescription = getString(R.string.text_playback_usage_for_capture_16c1f)
            adapter = ArrayAdapter(
                this@LabActivity,
                android.R.layout.simple_spinner_dropdown_item,
                LabCaptureUsage.entries.map { labText(it.label) },
            )
            val selected = LabCaptureUsage.fromValue(
                savedInstanceState?.getString("selectedUsage") ?: labPreferences.getString(PREF_USAGE, null),
            )
            setSelection(LabCaptureUsage.entries.indexOf(selected))
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(parent: AdapterView<*>?, view: android.view.View?, position: Int, id: Long) {
                    labPreferences.edit().putString(PREF_USAGE, LabCaptureUsage.entries.getOrElse(position) { LabCaptureUsage.All }.value).apply()
                }

                override fun onNothingSelected(parent: AdapterView<*>?) = Unit
            }
        }
        layout.addView(usage)
        layout.addView(TextView(this).apply { text = getString(R.string.text_opus_target_bitrate_for_the_next_capture_597b4) })
        bitrate = Spinner(this).apply {
            contentDescription = getString(R.string.text_opus_target_bitrate_for_capture_a26bd)
            adapter = ArrayAdapter(
                this@LabActivity,
                android.R.layout.simple_spinner_dropdown_item,
                OpusBitrate.entries.map { "${it.bitsPerSecond / 1_000} kbps" },
            )
            val selected = OpusBitrate.fromBitsPerSecond(
                savedInstanceState?.getInt("selectedBitrate", defaultBitrate)
                    ?: labPreferences.getInt(PREF_BITRATE, defaultBitrate),
            )
            setSelection(OpusBitrate.entries.indexOf(selected))
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(parent: AdapterView<*>?, view: android.view.View?, position: Int, id: Long) {
                    labPreferences.edit().putInt(PREF_BITRATE, OpusBitrate.entries.getOrElse(position) { OpusBitrate.STANDARD }.bitsPerSecond).apply()
                }

                override fun onNothingSelected(parent: AdapterView<*>?) = Unit
            }
        }
        layout.addView(bitrate)
        phoneAudioSwitch = Switch(this).apply {
            text = getString(R.string.text_keep_audio_playing_on_this_phone_37d9a)
            contentDescription = getString(R.string.text_phone_audio_playback_for_capture_eec42)
            isSaveEnabled = false
            isChecked = pendingPhoneAudio
            setOnCheckedChangeListener { _, checked ->
                pendingPhoneAudio = checked
                labPreferences.edit().putBoolean(PREF_PHONE_AUDIO, checked).apply()
                renderSharing()
            }
        }
        layout.addView(phoneAudioSwitch)
        layout.addView(TextView(this).apply {
            text = getString(R.string.text_captured_audio_is_silent_on_this_phone_62ad6)
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_start_adb_capture_a926d)
            setOnClickListener { startCapture(false) }
        })
        layout.addView(TextView(this).apply { text = getString(R.string.text_desktop_ipv4_for_udp_emulator_10_0_8fae6) })
        address = EditText(this).apply {
            hint = getString(R.string.text_desktop_ipv4_address_10_0_2_2_0d01b)
            contentDescription = getString(R.string.text_desktop_ipv4_address_for_udp_cc51b)
            keyListener = DigitsKeyListener.getInstance("0123456789.")
            setSingleLine(true)
            setText(savedInstanceState?.getString("address")
                ?: getPreferences(MODE_PRIVATE).getString("desktopAddress", DEFAULT_LAB_ADDRESS))
        }
        layout.addView(address)
        layout.addView(TextView(this).apply { text = getString(R.string.text_desktop_udp_port_25f63) })
        mediaPort = EditText(this).apply {
            contentDescription = getString(R.string.text_desktop_udp_port_25f63)
            keyListener = DigitsKeyListener.getInstance("0123456789")
            setSingleLine(true)
            setText(savedInstanceState?.getString("mediaPort")
                ?: labPreferences.getInt(PREF_MEDIA_PORT, DEFAULT_LAB_MEDIA_PORT).toString())
        }
        layout.addView(mediaPort)
        layout.addView(TextView(this).apply {
            text = getString(R.string.text_lab_invitation_optional_from_the_desktop_listener_35392)
        })
        invitation = EditText(this).apply {
            hint = getString(R.string.text_paste_lab_invitation_7108f)
            contentDescription = getString(R.string.text_lab_invitation_payload_4a24f)
            setSingleLine(true)
            setText(savedInstanceState?.getString("invitation") ?: "")
        }
        layout.addView(invitation)
        invitationUsesUdpAddress = Switch(this).apply {
            text = getString(R.string.text_use_invitation_address_for_udp_when_scanning_aa516)
            isSaveEnabled = false
            isChecked = savedInstanceState?.getBoolean("scanUsesInvitationAddress", true)
                ?: labPreferences.getBoolean(PREF_INVITATION_USES_UDP_ADDRESS, true)
            setOnCheckedChangeListener { _, checked ->
                labPreferences.edit().putBoolean(PREF_INVITATION_USES_UDP_ADDRESS, checked).apply()
            }
        }
        layout.addView(invitationUsesUdpAddress)
        layout.addView(Button(this).apply {
            text = getString(R.string.text_scan_lab_invitation_61546)
            setOnClickListener { scanInvitation(startAfterScan = false) }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_scan_and_start_paired_capture_f9f65)
            setOnClickListener { scanInvitation(startAfterScan = true) }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_paste_lab_invitation_7108f)
            setOnClickListener { pasteInvitation() }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_paste_invitation_and_start_paired_capture_ecccd)
            setOnClickListener { pasteInvitation(startAfterApply = true) }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_apply_invitation_payload_a90c3)
            setOnClickListener { applyInvitation() }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_apply_invitation_and_use_address_for_udp_bb24a)
            setOnClickListener { applyInvitation(useAddressForUdp = true) }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_apply_invitation_and_start_paired_capture_03594)
            setOnClickListener {
                if (!LabStatus.captureAdmission.canBegin()) {
                    showCaptureBusy()
                } else if (applyInvitation(useAddressForUdp = invitationUsesUdpAddress.isChecked)) {
                    startCapture(true, paired = true)
                }
            }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_clear_saved_lab_setup_e728e)
            setOnClickListener { clearSavedLabSetup() }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_start_udp_capture_0212b)
            setOnClickListener { startCapture(true) }
        })
        layout.addView(TextView(this).apply { text = getString(R.string.text_paired_lab_desktop_spki_hex_from_the_8645d) })
        pin = EditText(this).apply {
            hint = getString(R.string.text_paste_desktop_spki_hex_be891)
            contentDescription = getString(R.string.text_paired_lab_desktop_spki_d2f40)
            setSingleLine(true)
            setText(savedInstanceState?.getString("pin") ?: labPreferences.getString(PREF_PIN, ""))
        }
        layout.addView(pin)
        layout.addView(Button(this).apply {
            text = getString(R.string.text_paste_desktop_spki_37ff1)
            setOnClickListener { pasteDesktopSpki() }
        })
        layout.addView(TextView(this).apply { text = getString(R.string.text_paired_control_ipv4_adb_reverse_127_0_3d5ad) })
        host = EditText(this).apply {
            hint = getString(R.string.text_desktop_control_ipv4_address_bb07a)
            contentDescription = getString(R.string.text_paired_control_ipv4_address_702b4)
            keyListener = DigitsKeyListener.getInstance("0123456789.")
            setSingleLine(true)
            setText(savedInstanceState?.getString("host") ?: labPreferences.getString(PREF_HOST, "127.0.0.1"))
        }
        layout.addView(host)
        layout.addView(TextView(this).apply { text = getString(R.string.text_paired_control_tcp_port_0b562) })
        controlPort = EditText(this).apply {
            contentDescription = getString(R.string.text_paired_control_tcp_port_0b562)
            keyListener = DigitsKeyListener.getInstance("0123456789")
            setSingleLine(true)
            setText(savedInstanceState?.getString("controlPort") ?: labPreferences.getInt(PREF_CONTROL_PORT, DEFAULT_LAB_CONTROL_PORT).toString())
        }
        layout.addView(controlPort)
        layout.addView(Button(this).apply {
            text = getString(R.string.text_use_udp_address_for_control_96005)
            setOnClickListener {
                val parsed = parseLabAddress(address.text.toString())
                if (parsed == null) {
                    showSetupFeedback("Enter a valid desktop IPv4 address for UDP.")
                } else {
                    host.setText(parsed.hostAddress)
                }
            }
        })
        layout.addView(Button(this).apply {
            text = getString(R.string.text_use_control_address_for_udp_0b7bb)
            setOnClickListener {
                val parsed = parseLabAddress(host.text.toString())
                if (parsed == null) {
                    showSetupFeedback("Enter a non-loopback control IPv4 address before copying it to UDP.")
                } else {
                    address.setText(parsed.hostAddress)
                }
            }
        })
        layout.addView(TextView(this).apply {
            text = getString(R.string.text_new_test_tones_use_the_current_capture_75a50)
        })
        developerView = ScrollView(this).apply { addView(layout) }
        if (everydayUi) {
            layout.addView(Button(this).apply {
                setText(R.string.back_to_sharing)
                setOnClickListener { showDeveloperTools(false) }
            }, 0)
            sharingView = SharingView(this,
                onPrimary = { sharingAction() },
                onScan = { chooseComputer() },
                onPaste = { pasteSharingInvitation() },
                onTools = { showDeveloperTools(true) },
                onPhoneAudio = { if (LabStatus.captureAdmission.canBegin()) phoneAudioSwitch.isChecked = it },
                onMuted = { muted ->
                    startService(Intent(this, LabCaptureService::class.java)
                        .setAction(LabCaptureService.ACTION_SET_MUTED).putExtra(LabCaptureService.EXTRA_MUTED, muted))
                    if (!muted && sharingGain == 0) startService(Intent(this, LabCaptureService::class.java)
                        .setAction(LabCaptureService.ACTION_SET_GAIN).putExtra(LabCaptureService.EXTRA_GAIN, DEFAULT_SENDER_GAIN))
                },
                onCopyAddress = { address ->
                    getSystemService(ClipboardManager::class.java).setPrimaryClip(
                        ClipData.newPlainText(getString(R.string.app_name), address))
                    Toast.makeText(this, R.string.address_copied, Toast.LENGTH_SHORT).show()
                },
                onForget = { if (LabStatus.captureAdmission.canBegin()) clearSavedLabSetup() },
                onSettings = { openSharingSettings() },
            )
            setContentView(FrameLayout(this).apply {
                addView(developerView)
                addView(sharingView.view)
            })
            showDeveloperTools(savedInstanceState?.getBoolean("showingTools") == true && intent?.action != SharingActivity.ACTION_SHOW_SHARING)
            renderSharing()
        } else setContentView(developerView)
        if (savedInstanceState == null) handleIncomingInvitation(intent)
        if (savedInstanceState == null && importedInvitation != null && intent?.action != Intent.ACTION_SEND) {
            LabStatus.publishIfIdle("Restored the last lab setup. Check the UDP address before starting.")
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (everydayUi && intent.action == SharingActivity.ACTION_SHOW_SHARING) showDeveloperTools(false)
        handleIncomingInvitation(intent)
    }

    private fun renderSharing() {
        if (!::sharingView.isInitialized) return
        val busy = !LabStatus.captureAdmission.canBegin()
        sharingView.render(
            sharingPhase(sharingInvitation != null, busy, LabStatus.captureUsage != null, sharingSignal, sharingMessage, stoppingSharing, LabStatus.captureAdmission.cancellationPending()),
            hasInvitation = sharingInvitation != null || busy,
            address = if (LabStatus.captureUsage != null) activeDestination.orEmpty() else if (busy) pendingHost else sharingInvitation?.address.orEmpty(),
            rawMessage = sharingMessage,
            busy = busy,
            mutedSending = sharingMuted || sharingGain == 0,
            phonePlayback = phoneAudioSwitch.isChecked,
        )
    }

    private fun showDeveloperTools(show: Boolean) {
        showingTools = show
        developerView.visibility = if (show) View.VISIBLE else View.GONE
        sharingView.view.visibility = if (show) View.GONE else View.VISIBLE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            toolsBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            toolsBackCallback = if (show) OnBackInvokedCallback { showDeveloperTools(false) } else null
            toolsBackCallback?.let { onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, it) }
        }
        if (!show) renderSharing()
    }

    @Deprecated("Deprecated in Java")
    @SuppressLint("GestureBackNavigation") // API 33+ uses the registered platform callback above.
    override fun onBackPressed() {
        if (everydayUi && showingTools) showDeveloperTools(false) else super.onBackPressed()
    }

    private fun sharingAction() {
        if (!LabStatus.captureAdmission.canBegin()) {
            if (LabStatus.captureAdmission.cancelPending()) {
                clearPendingInvitation()
                LabStatus.publish("Capture start cancelled. Close the permission or screen-capture dialog before retrying.")
            } else {
                stoppingSharing = true
                renderSharing()
                startService(Intent(this, LabCaptureService::class.java).setAction("stop"))
            }
            return
        }
        val target = sharingInvitation
        if (target == null) { scanInvitation(false); return }
        invitation.setText(target.text)
        if (!applyInvitation(useAddressForUdp = true)) return
        usage.setSelection(LabCaptureUsage.entries.indexOf(LabCaptureUsage.All))
        bitrate.setSelection(OpusBitrate.entries.indexOf(OpusBitrate.STANDARD))
        startCapture(true, paired = true)
    }

    private fun chooseComputer() {
        if (!LabStatus.captureAdmission.canBegin()) { showCaptureBusy(); return }
        val dark = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        android.app.AlertDialog.Builder(this, if (dark) android.R.style.Theme_Material_Dialog_Alert else android.R.style.Theme_Material_Light_Dialog_Alert)
            .setTitle(R.string.connect_computer)
            .setItems(arrayOf(getString(R.string.scan_code), getString(R.string.paste_invitation))) { _, which ->
                if (which == 0) scanInvitation(false) else pasteSharingInvitation()
            }.setNegativeButton(android.R.string.cancel, null).show()
    }

    private fun openSharingSettings() {
        if (!LabStatus.captureAdmission.canBegin()) { showCaptureBusy(); return }
        try {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, R.string.app_settings_unavailable, Toast.LENGTH_LONG).show()
        }
    }

    private fun pasteSharingInvitation() {
        val clipboard = getSystemService(ClipboardManager::class.java)
        val text = clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()
        importSharingInvitation(text)
    }

    private fun importSharingInvitation(text: String?) {
        if (!LabStatus.captureAdmission.canBegin()) {
            Toast.makeText(this, R.string.replace_invitation, Toast.LENGTH_SHORT).show()
            return
        }
        val target = text?.let { parseSharingInvitation(it) }
        if (target == null) {
            LabStatus.publish(if (text.isNullOrBlank()) "Copy the connection invitation from your computer first." else "This invitation could not be read. Scan the current code on your computer.")
            return
        }
        invitation.setText(target.text)
        if (!applyInvitation(useAddressForUdp = true)) return
        sharingInvitation = target
        labPreferences.edit().putString("sharingInvitation", target.text).apply()
        LabStatus.publish("Invitation ready. Tap Start sharing to connect.")
    }

    override fun onStart() {
        super.onStart()
        LabStatus.observe(statusObserver)
        LabStatus.observeSignal(signalObserver)
        LabStatus.observeCaptureDuration(durationObserver)
        LabStatus.observeSenderQueueDrops(dropsObserver)
        LabStatus.observeSentPackets(sentPacketsObserver)
        LabStatus.observeSenderInterval(senderIntervalObserver)
        LabStatus.observeEncoderRate(rateObserver)
        LabStatus.observeSessionConfig(sessionObserver)
        LabStatus.observeSenderMuted(muteObserver)
        LabStatus.observeSenderGain(gainObserver)
        LabStatus.observeClippedFrames(clippingObserver)
        LabStatus.observeClippedInterval(clippingIntervalObserver)
        LabStatus.observePhoneAudio(phoneAudioObserver)
    }

    override fun onResume() {
        super.onResume()
        if (!everydayUi || !LabStatus.captureAdmission.canBegin()) return
        val permission = sharingPermission(sharingMessage) ?: return
        if (checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) {
            LabStatus.publish(if (sharingInvitation != null) "Invitation ready. Tap Start sharing to connect." else "Idle")
        }
    }

    override fun onStop() {
        stopLatencyProbe()
        if (!isChangingConfigurations) {
            stopTone()
            toneButton.text = getString(R.string.text_start_test_tone_2a9bc)
        }
        LabStatus.remove(statusObserver)
        LabStatus.removeSignal(signalObserver)
        LabStatus.removeCaptureDuration(durationObserver)
        LabStatus.removeSenderQueueDrops(dropsObserver)
        LabStatus.removeSentPackets(sentPacketsObserver)
        LabStatus.removeSenderInterval(senderIntervalObserver)
        LabStatus.removeEncoderRate(rateObserver)
        LabStatus.removeSessionConfig(sessionObserver)
        LabStatus.removeSenderMuted(muteObserver)
        LabStatus.removeSenderGain(gainObserver)
        LabStatus.removeClippedFrames(clippingObserver)
        LabStatus.removeClippedInterval(clippingIntervalObserver)
        LabStatus.removePhoneAudio(phoneAudioObserver)
        super.onStop()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putBoolean("showingTools", showingTools)
        outState.putBoolean("stoppingSharing", stoppingSharing)
        outState.putBoolean("udpMode", udpMode)
        outState.putBoolean("pairedMode", pairedMode)
        outState.putString("pendingAddress", pendingAddress)
        outState.putInt("pendingMediaPort", pendingMediaPort)
        outState.putString("pendingPin", pendingPin)
        outState.putString("pendingHost", pendingHost)
        outState.putInt("pendingControlPort", pendingControlPort)
        outState.putString("pendingUsage", pendingUsage.value)
        outState.putString("selectedUsage", selectedUsage().value)
        outState.putInt("pendingBitrate", pendingBitrate.bitsPerSecond)
        outState.putBoolean("phoneAudio", phoneAudioSwitch.isChecked)
        outState.putInt("selectedBitrate", selectedBitrate().bitsPerSecond)
        importedInvitation?.let { outState.putString("importedInvitation", labHex(it)) }
        pendingInvitation?.let { outState.putByteArray("pendingInvitation", it.copyOf()) }
        outState.putString("address", address.text.toString())
        outState.putString("mediaPort", mediaPort.text.toString())
        outState.putString("invitation", invitation.text.toString())
        outState.putBoolean("scanUsesInvitationAddress", invitationUsesUdpAddress.isChecked)
        outState.putString("setupMessage", setupMessage)
        outState.putString("pin", pin.text.toString())
        outState.putString("host", host.text.toString())
        outState.putString("controlPort", controlPort.text.toString())
        super.onSaveInstanceState(outState)
    }

    private fun startCapture(udp: Boolean, paired: Boolean = false) {
        if (!LabStatus.captureAdmission.canBegin()) {
            showCaptureBusy()
            return
        }
        var replacedInvitation = false
        if (udp) {
            val parsed = parseLabAddress(address.text.toString())
            if (parsed == null) {
                LabStatus.publish("Enter a valid desktop IPv4 address for UDP.")
                return
            }
            val port = parseLabMediaPort(mediaPort.text.toString())
            if (port == null) {
                LabStatus.publish("Enter a desktop UDP port from 1 to 65535.")
                return
            }
            pendingAddress = requireNotNull(parsed.hostAddress)
            pendingMediaPort = port
            labPreferences.edit().putString("desktopAddress", pendingAddress).putInt(PREF_MEDIA_PORT, port).apply()
        }
        if (paired) {
            val enteredHost = host.text.toString().trim()
            val parsedHost = if (enteredHost == "127.0.0.1") enteredHost else parseLabAddress(enteredHost)?.hostAddress
            if (parsedHost == null) {
                LabStatus.publish("Enter a valid paired control IPv4 address.")
                return
            }
            val parsedControlPort = parseLabMediaPort(controlPort.text.toString())
            if (parsedControlPort == null) {
                LabStatus.publish("Enter a paired control TCP port from 1 to 65535.")
                return
            }
            val entered = pin.text.toString().trim()
            if (runCatching { labInvitation(entered, parsedHost, parsedControlPort).fill(0) }.isFailure) {
                LabStatus.publish("Paste the desktop listener's complete SPKI_HEX.")
                return
            }
            if (importedInvitation != null && (!entered.equals(importedPin, ignoreCase = true) || parsedHost != importedHost || parsedControlPort != importedControlPort)) {
                importedInvitation?.fill(0)
                importedInvitation = null
                labPreferences.edit().remove(PREF_INVITATION).apply()
                replacedInvitation = true
            }
            pendingPin = entered
            pendingHost = parsedHost
            pendingControlPort = parsedControlPort
            labPreferences.edit()
                .putString(PREF_PIN, entered)
                .putString(PREF_HOST, parsedHost)
                .putInt(PREF_CONTROL_PORT, parsedControlPort)
                .apply()
        }
        udpMode = udp
        pairedMode = paired
        pendingUsage = selectedUsage()
        pendingBitrate = selectedBitrate()
        pendingPhoneAudio = phoneAudioSwitch.isChecked
        val needsPermission = checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED
        val needsNotification = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        if (!LabStatus.captureAdmission.begin(needsPermission, needsNotification)) {
            showCaptureBusy()
            return
        }
        clearPendingInvitation()
        pendingInvitation = if (paired) importedInvitation?.copyOf() else null
        setupMessage = if (replacedInvitation) {
            "Connection settings changed; using the manual lab setup instead of the imported invitation."
        } else ""
        setupFeedback.text = labText(setupMessage)
        retryButton.visibility = View.GONE
        retryHint.visibility = View.GONE
        stoppingSharing = false
        renderSharing()
        if (needsPermission) {
            try {
                requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
            } catch (_: RuntimeException) {
                LabStatus.captureAdmission.launchFailed()
                clearPendingInvitation()
                LabStatus.publish("Unable to request microphone permission. Try again.")
            }
        } else if (needsNotification) requestNotificationPermission() else requestProjection()
    }

    private fun selectedUsage(): LabCaptureUsage =
        LabCaptureUsage.entries.getOrElse(usage.selectedItemPosition) { LabCaptureUsage.All }

    private fun selectedBitrate(): OpusBitrate =
        OpusBitrate.entries.getOrElse(bitrate.selectedItemPosition) { OpusBitrate.STANDARD }

    private fun showCaptureBusy() {
        Toast.makeText(this, getString(R.string.text_capture_is_already_starting_running_or_stopping_f05e6), Toast.LENGTH_SHORT).show()
    }

    private fun clearPendingInvitation() {
        pendingInvitation?.fill(0)
        pendingInvitation = null
    }

    private fun showSetupFeedback(message: String) {
        if (LabStatus.captureAdmission.canBegin()) {
            setupMessage = ""
            setupFeedback.text = ""
            LabStatus.publish(message)
        } else {
            setupMessage = message
            setupFeedback.text = getString(R.string.lab_next_setup, labText(message))
        }
    }

    private fun updateRetryButton() {
        if (!::retryButton.isInitialized) return
        val transport = LabStatus.retryTransport
        val retryable = LabStatus.captureAdmission.canBegin() && transport != null
        retryButton.visibility = if (retryable) View.VISIBLE else View.GONE
        retryHint.visibility = retryButton.visibility
        retryHint.text = if (retryable) getString(R.string.retry_transport_value, labText(transport!!.label)) else ""
    }

    private fun copyLabEvidence() {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(
            ClipData.newPlainText(getString(R.string.text_sonimesh_lab_evidence_f94e2), LabStatus.copyableEvidence()),
        )
        Toast.makeText(this, getString(R.string.text_lab_evidence_copied_f4b42), Toast.LENGTH_SHORT).show()
    }

    private fun shareLabEvidence() {
        try {
            startActivity(
                Intent.createChooser(
                    buildLabEvidenceShareIntent(LabStatus.copyableEvidence()),
                    getString(R.string.text_share_lab_evidence_56645),
                ),
            )
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, getString(R.string.text_no_app_is_available_to_share_lab_a31db), Toast.LENGTH_SHORT).show()
        }
    }

    private fun scanInvitation(startAfterScan: Boolean) {
        if (startAfterScan && !LabStatus.captureAdmission.canBegin()) {
            showCaptureBusy()
            return
        }
        val options = ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            .setCaptureActivity(InvitationScannerActivity::class.java)
            .addExtra(com.google.zxing.client.android.Intents.Scan.SHOW_MISSING_CAMERA_PERMISSION_DIALOG, false)
            .setPrompt(getString(R.string.scan_prompt))
            .setBeepEnabled(false)
        startActivityForResult(options.createScanIntent(this), if (startAfterScan) 4 else 3)
    }

    private fun pasteInvitation(startAfterApply: Boolean = false) {
        if (startAfterApply && !LabStatus.captureAdmission.canBegin()) {
            showCaptureBusy()
            return
        }
        val text = getSystemService(ClipboardManager::class.java).primaryClip
            ?.takeIf { it.itemCount > 0 }
            ?.getItemAt(0)
            ?.coerceToText(this)
            ?.toString()
        if (setInvitationText(text, "Invitation pasted. Apply it to continue.", "Copy the lab invitation first.") && startAfterApply) {
            if (applyInvitation(useAddressForUdp = invitationUsesUdpAddress.isChecked)) {
                startCapture(true, paired = true)
            }
        }
    }

    private fun handleIncomingInvitation(source: Intent?) {
        if (source?.action != Intent.ACTION_SEND || source.type != "text/plain") return
        if (everydayUi) {
            importSharingInvitation(source.getStringExtra(Intent.EXTRA_TEXT))
            return
        }
        setInvitationText(
            source.getStringExtra(Intent.EXTRA_TEXT),
            "Invitation received from share. Apply it to continue.",
            "The shared invitation is empty.",
        )
    }

    private fun setInvitationText(value: String?, successMessage: String, emptyMessage: String): Boolean {
        val text = value?.trim()
        when {
            text.isNullOrEmpty() -> {
                showSetupFeedback(emptyMessage)
                return false
            }
            else -> {
                try {
                    parseLabInvitationText(text).payload.fill(0)
                    invitation.setText(text)
                    showSetupFeedback(successMessage)
                    return true
                } catch (_: IllegalArgumentException) {
                    showSetupFeedback("Paste a valid lab invitation payload.")
                    return false
                }
            }
        }
    }

    private fun pasteDesktopSpki() {
        val text = getSystemService(ClipboardManager::class.java).primaryClip
            ?.takeIf { it.itemCount > 0 }
            ?.getItemAt(0)
            ?.coerceToText(this)
            ?.toString()
            ?.trim()
        if (text.isNullOrEmpty()) {
            showSetupFeedback("Copy the desktop SPKI_HEX first.")
            return
        }
        try {
            labInvitation(text).fill(0)
            pin.setText(text)
            showSetupFeedback("Desktop SPKI pasted. Enter the control address and start paired capture.")
        } catch (_: IllegalArgumentException) {
            showSetupFeedback("The copied desktop SPKI_HEX is invalid.")
        }
    }

    private fun applyInvitation(useAddressForUdp: Boolean = false): Boolean {
        var raw: ByteArray? = null
        var retained = false
        try {
            val parsed = parseLabInvitationText(invitation.text.toString())
            raw = parsed.payload
            val decoded = PairingQr.decode(requireNotNull(raw))
            try {
                val udpAddress = parseLabAddress(decoded.controlHost)
                require(decoded.controlHost == "127.0.0.1" || udpAddress != null)
                val decodedPin = labHex(decoded.desktopTlsSpki)
                pin.setText(decodedPin)
                host.setText(decoded.controlHost)
                controlPort.setText(decoded.controlPort.toString())
                parsed.mediaPort?.let { port ->
                    mediaPort.setText(port.toString())
                    labPreferences.edit().putInt(PREF_MEDIA_PORT, port).apply()
                }
                if (useAddressForUdp && udpAddress != null) {
                    address.setText(udpAddress.hostAddress)
                    labPreferences.edit().putString("desktopAddress", udpAddress.hostAddress).apply()
                }
                importedInvitation?.fill(0)
                importedInvitation = raw
                importedPin = decodedPin
                importedHost = decoded.controlHost
                importedControlPort = decoded.controlPort
                labPreferences.edit()
                    .putString(PREF_INVITATION, labHex(raw))
                    .putString(PREF_PIN, decodedPin)
                    .putString(PREF_HOST, decoded.controlHost)
                    .putInt(PREF_CONTROL_PORT, decoded.controlPort)
                    .apply()
                retained = true
                invitation.setText("")
                val portMessage = parsed.mediaPort?.let { " UDP port set to $it." } ?: ""
                val addressMessage = if (useAddressForUdp && udpAddress != null) " UDP uses the same address."
                    else " Check the desktop IPv4 for UDP separately."
                val controlMessage = if (decoded.controlPort != DEFAULT_LAB_CONTROL_PORT) " Control TCP port ${decoded.controlPort}." else ""
                showSetupFeedback("Invitation applied.$portMessage$addressMessage$controlMessage")
            } finally {
                decoded.pairingId.fill(0)
                decoded.pairingSecret.fill(0)
                decoded.desktopTlsSpki.fill(0)
            }
        } catch (_: IllegalArgumentException) {
            showSetupFeedback("Paste a valid lab invitation payload.")
        } finally {
            if (!retained) raw?.fill(0)
        }
        return retained
    }

    private fun clearSavedLabSetup() {
        sharingInvitation = null
        labPreferences.edit().remove("sharingInvitation").apply()
        importedInvitation?.fill(0)
        importedInvitation = null
        importedPin = ""
        importedHost = ""
        importedControlPort = DEFAULT_LAB_CONTROL_PORT
        invitationUsesUdpAddress.isChecked = true
        labPreferences.edit()
            .remove(PREF_INVITATION)
            .remove(PREF_PIN)
            .remove(PREF_HOST)
            .remove(PREF_CONTROL_PORT)
            .remove("desktopAddress")
            .remove(PREF_MEDIA_PORT)
            .remove(PREF_INVITATION_USES_UDP_ADDRESS)
            .apply()
        invitation.setText("")
        pin.setText("")
        host.setText("127.0.0.1")
        controlPort.setText(DEFAULT_LAB_CONTROL_PORT.toString())
        address.setText(DEFAULT_LAB_ADDRESS)
        mediaPort.setText(DEFAULT_LAB_MEDIA_PORT.toString())
        showSetupFeedback("Saved lab setup cleared.")
    }

    internal fun applyScannedInvitation(contents: String?, startAfterScan: Boolean = false) {
        if (everydayUi && !showingTools) {
            if (contents != null) importSharingInvitation(contents)
            return
        }
        if (contents == null || contents.length > MAX_LAB_INVITATION_TEXT) {
            showSetupFeedback("Scan a valid lab invitation, or paste its payload.")
            return
        }
        invitation.setText(contents)
        if (applyInvitation(useAddressForUdp = invitationUsesUdpAddress.isChecked) && startAfterScan) {
            startCapture(true, paired = true)
        }
    }

    private fun onScannerResult(resultCode: Int, contents: String?, startAfterScan: Boolean) {
        if (resultCode == RESULT_OK) applyScannedInvitation(contents, startAfterScan)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == 1) {
            val granted = grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED
            val cancelled = LabStatus.captureAdmission.cancellationPending()
            if (!LabStatus.captureAdmission.permissionResult(granted)) {
                if (cancelled && LabStatus.captureAdmission.canBegin()) LabStatus.publish("Capture start cancelled.")
                return
            }
            if (granted) {
                if (LabStatus.captureAdmission.awaitingNotification()) requestNotificationPermission() else requestProjection()
            }
            else {
                clearPendingInvitation()
                LabStatus.publish("Microphone permission is required for playback capture.")
            }
        } else if (requestCode == 5) {
            val granted = grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED
            val cancelled = LabStatus.captureAdmission.cancellationPending()
            if (!LabStatus.captureAdmission.notificationResult(granted)) {
                if (cancelled && LabStatus.captureAdmission.canBegin()) LabStatus.publish("Capture start cancelled.")
                return
            }
            if (granted) requestProjection()
            else {
                clearPendingInvitation()
                LabStatus.publish("Notification permission is required to show capture controls. Enable it in app settings and try again.")
            }
        }
    }

    private fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        try {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 5)
        } catch (_: RuntimeException) {
            LabStatus.captureAdmission.launchFailed()
            clearPendingInvitation()
            LabStatus.publish("Unable to request notification permission. Try again.")
        }
    }

    private fun requestProjection() {
        try {
            val manager = getSystemService(MediaProjectionManager::class.java)
            startActivityForResult(manager.createScreenCaptureIntent(), 2)
        } catch (_: RuntimeException) {
            LabStatus.captureAdmission.launchFailed()
            clearPendingInvitation()
            LabStatus.publish("Unable to request screen capture. Try again.")
        }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == 3 || requestCode == 4) {
            if (data?.getBooleanExtra(com.google.zxing.client.android.Intents.Scan.MISSING_CAMERA_PERMISSION, false) == true) {
                showSetupFeedback("Camera permission was not granted. Allow camera access to scan an invitation, or paste it instead.")
                return
            }
            onScannerResult(resultCode, data?.getStringExtra("SCAN_RESULT"), startAfterScan = requestCode == 4)
            return
        }
        if (requestCode == 2) {
            val granted = resultCode == RESULT_OK && data != null
            val cancelled = LabStatus.captureAdmission.cancellationPending()
            if (!LabStatus.captureAdmission.projectionResult(granted)) {
                if (cancelled && LabStatus.captureAdmission.canBegin()) LabStatus.publish("Capture start cancelled.")
                return
            }
            if (!granted) {
                clearPendingInvitation()
                LabStatus.publish("Screen capture consent was not granted.")
                return
            }
            try {
                startForegroundService(Intent(this, LabCaptureService::class.java).apply {
                    putExtra("resultCode", resultCode)
                    putExtra("resultData", data)
                    putExtra("udpMode", udpMode)
                    putExtra("udpAddress", pendingAddress)
                    putExtra("udpPort", pendingMediaPort)
                    putExtra("pairedMode", pairedMode)
                    putExtra("captureUsage", pendingUsage.value)
                    putExtra("bitrate", pendingBitrate.bitsPerSecond)
                    putExtra("phoneAudio", pendingPhoneAudio)
                    if (pairedMode) {
                        putExtra("pairedPin", pendingPin)
                        putExtra("pairedHost", pendingHost)
                        putExtra("pairedControlPort", pendingControlPort)
                        pendingInvitation?.let { putExtra("pairedInvitation", it.copyOf()) }
                    }
                })
            } catch (_: RuntimeException) {
                LabStatus.captureAdmission.launchFailed()
                LabStatus.publish("Unable to start capture. Try again.")
            } finally {
                clearPendingInvitation()
            }
        }
    }

    private fun toggleTone() {
        if (tone != null) {
            stopTone()
            return
        }
        stopLatencyProbe()
        val usage = (LabStatus.captureUsage ?: selectedUsage()).usages.first()
        for (format in testToneFormats) {
            val samples = testToneSamples(format.sampleRate, format.channels)
            var track: AudioTrack? = null
            try {
                track = AudioTrack.Builder()
                    .setAudioAttributes(AudioAttributes.Builder().setUsage(usage).build())
                    .setAudioFormat(AudioFormat.Builder().setSampleRate(format.sampleRate)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(format.channelMask).build())
                    .setTransferMode(AudioTrack.MODE_STATIC)
                    .setBufferSizeInBytes(samples.size * Short.SIZE_BYTES)
                    .build()
                check(track.write(samples, 0, samples.size) == samples.size)
                check(track.setLoopPoints(0, format.sampleRate, -1) == AudioTrack.SUCCESS)
                track.play()
                tone = track
                return
            } catch (_: RuntimeException) {
                track?.release()
            }
        }
        LabStatus.publish("Unable to play test tone on this device.")
    }

    override fun onRetainNonConfigurationInstance(): Any? = tone

    private fun toggleLatencyProbe() {
        if (latencyProbe != null) {
            stopLatencyProbe()
            return
        }
        val captureUsage = LabStatus.captureUsage
        if (captureUsage == null) {
            Toast.makeText(this, getString(R.string.text_start_capture_before_playing_the_latency_probe_aad85), Toast.LENGTH_SHORT).show()
            return
        }
        stopTone()
        toneButton.text = getString(R.string.text_start_test_tone_2a9bc)
        val samples = latencyProbeSamples()
        var track: AudioTrack? = null
        try {
            track = AudioTrack.Builder()
                .setAudioAttributes(AudioAttributes.Builder().setUsage(captureUsage.usages.first()).build())
                .setAudioFormat(AudioFormat.Builder().setSampleRate(LATENCY_PROBE_RATE)
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
                .setTransferMode(AudioTrack.MODE_STATIC)
                .setBufferSizeInBytes(samples.size * Short.SIZE_BYTES)
                .build()
            check(track.write(samples, 0, samples.size) == samples.size)
            check(track.setNotificationMarkerPosition(samples.size) == AudioTrack.SUCCESS)
            track.setPlaybackPositionUpdateListener(object : AudioTrack.OnPlaybackPositionUpdateListener {
                override fun onMarkerReached(completed: AudioTrack) {
                    if (latencyProbe === completed) stopLatencyProbe()
                }
                override fun onPeriodicNotification(track: AudioTrack) = Unit
            }, probeHandler)
            track.play()
            check(track.playState == AudioTrack.PLAYSTATE_PLAYING)
            latencyProbe = track
            probeButton.text = getString(R.string.text_stop_latency_probe_95a38)
            val timeout = Runnable { stopLatencyProbe() }
            probeTimeout = timeout
            probeHandler.postDelayed(timeout, 6_000)
        } catch (_: RuntimeException) {
            track?.release()
            Toast.makeText(this, getString(R.string.text_unable_to_play_the_48_khz_latency_fa910), Toast.LENGTH_SHORT).show()
        }
    }

    private fun stopLatencyProbe() {
        probeTimeout?.let(probeHandler::removeCallbacks)
        probeTimeout = null
        latencyProbe?.let {
            latencyProbe = null
            try { it.stop() } finally { it.release() }
        }
        if (::probeButton.isInitialized) probeButton.text = getString(R.string.text_play_latency_probe_06f7f)
    }

    private fun stopTone() {
        tone?.let {
            try {
                it.stop()
            } finally {
                it.release()
                tone = null
            }
        }
    }

    internal fun isTestTonePlaying(): Boolean = tone?.playState == AudioTrack.PLAYSTATE_PLAYING

    internal fun testToneUsage(): Int? = tone?.audioAttributes?.usage

    override fun onDestroy() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            toolsBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
        }
        stopLatencyProbe()
        importedInvitation?.fill(0)
        importedInvitation = null
        clearPendingInvitation()
        if (!isChangingConfigurations) stopTone()
        tone = null
        super.onDestroy()
    }
}

internal fun buildLabEvidenceShareIntent(evidence: String): Intent =
    Intent(Intent.ACTION_SEND).apply {
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, evidence)
    }

private const val PREF_INVITATION = "labInvitation"
private const val PREF_PIN = "labPin"
private const val PREF_HOST = "labHost"
private const val PREF_CONTROL_PORT = "labControlPort"
private const val PREF_USAGE = "labCaptureUsage"
private const val PREF_BITRATE = "labBitrate"
private const val PREF_PHONE_AUDIO = "labPhoneAudio"
private const val PREF_MEDIA_PORT = "labMediaPort"
private const val PREF_INVITATION_USES_UDP_ADDRESS = "labInvitationUsesUdpAddress"
