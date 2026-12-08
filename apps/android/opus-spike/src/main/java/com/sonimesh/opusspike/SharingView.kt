package com.sonimesh.opusspike

import android.app.Activity
import android.app.AlertDialog
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.widget.Button
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView

/** The everyday sender screen. No audio or connection ownership lives here. */
internal class SharingView(
    private val activity: Activity,
    private val onPrimary: () -> Unit,
    private val onScan: () -> Unit,
    private val onPaste: () -> Unit,
    private val onTools: () -> Unit,
    private val onPhoneAudio: (Boolean) -> Unit,
    private val onUnmute: () -> Unit,
) {
    private val dark = activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    private val ink = Color.parseColor(if (dark) "#E4EEEA" else "#182C29")
    private val muted = Color.parseColor(if (dark) "#A5B8AF" else "#60706B")
    private val surface = Color.parseColor(if (dark) "#1B2723" else "#FFFFFF")
    private val canvas = Color.parseColor(if (dark) "#121B19" else "#F3F6F4")
    private val accent = Color.parseColor(if (dark) "#73D6B8" else "#087968")
    private val soft = Color.parseColor(if (dark) "#263D34" else "#E5F3ED")
    private val root = LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(24), dp(20), dp(24), dp(24))
    }
    val view = ScrollView(activity).apply {
        isFillViewport = true
        setBackgroundColor(canvas)
        addView(root)
        setOnApplyWindowInsetsListener { v, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars())
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            val lightBars = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            v.windowInsetsController?.setSystemBarsAppearance(if (dark) 0 else lightBars, lightBars)
            insets
        }
    }
    private val title = label("", 28, ink, true)
    private val detail = label("", 15, muted)
    private val target = label("", 19, ink, true)
    private val targetHint = label("", 13, muted)
    private val message = label("", 14, muted)
    private val primary = button(R.string.connect_computer, true, onPrimary)
    private val paste = button(R.string.paste_invitation, false, onPaste)
    private val change = button(R.string.change_computer, false, onScan)
    private val unmute = button(R.string.unmute_sender, false, onUnmute)
    private val destination = LinearLayout(activity)
    private var phoneAudio = false
    private var active = false

    init {
        val header = LinearLayout(activity).apply { gravity = Gravity.CENTER_VERTICAL }
        header.addView(label(activity.getString(R.string.app_name), 20, ink, true), LinearLayout.LayoutParams(0, -2, 1f))
        header.addView(label(activity.getString(R.string.experimental), 12, muted))
        root.addView(header)
        val hero = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(20), dp(30), dp(20), dp(30))
            background = rounded(surface, 24)
        }
        hero.addView(ImageView(activity).apply {
            setImageResource(R.drawable.ic_computer)
            imageTintList = ColorStateList.valueOf(accent)
            setPadding(dp(18), dp(18), dp(18), dp(18))
            background = rounded(soft, 24)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }, LinearLayout.LayoutParams(dp(80), dp(80)).apply { bottomMargin = dp(24) })
        title.gravity = Gravity.CENTER
        title.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        detail.gravity = Gravity.CENTER
        hero.addView(title, full())
        hero.addView(detail, full(12))
        root.addView(hero, full(28))
        destination.apply {
            orientation = LinearLayout.VERTICAL
            background = rounded(surface, 20)
            setPadding(dp(22), dp(20), dp(22), dp(20))
        }
        destination.addView(label(activity.getString(R.string.target_caption), 11, muted, true))
        destination.addView(target, full(8))
        destination.addView(targetHint, full(8))
        destination.addView(change, full(10))
        root.addView(destination, full(16))
        message.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        root.addView(message, full(14))
        root.addView(unmute, full(8))
        root.addView(primary, full(18))
        root.addView(paste, full(4))
        root.addView(button(R.string.help_action, false) { showHelp() }, full(12))
        root.addView(label(activity.getString(R.string.lab_notice), 12, muted).apply { gravity = Gravity.CENTER }, full(14))
    }

    fun render(phase: SharingPhase, hasInvitation: Boolean, address: String, rawMessage: String, busy: Boolean, mutedSending: Boolean, phonePlayback: Boolean) {
        active = busy
        phoneAudio = phonePlayback
        val texts = when (phase) {
            SharingPhase.Welcome -> R.string.welcome_title to R.string.welcome_detail
            SharingPhase.Ready -> R.string.ready_title to R.string.ready_detail
            SharingPhase.Authorizing -> R.string.authorizing_title to R.string.authorizing_detail
            SharingPhase.Cancelling -> R.string.cancelling_title to R.string.cancelling_detail
            SharingPhase.Cancelled -> R.string.cancelled_title to R.string.cancelled_detail
            SharingPhase.Connecting -> R.string.connecting_title to R.string.connecting_detail
            SharingPhase.Sharing -> R.string.sharing_title to R.string.sharing_detail
            SharingPhase.Silent -> R.string.silent_title to R.string.silent_detail
            SharingPhase.Reconnecting -> R.string.reconnecting_title to R.string.reconnecting_detail
            SharingPhase.Stopping -> R.string.stopping_title to R.string.stopping_detail
            SharingPhase.Ended -> R.string.ended_title to R.string.ended_detail
            SharingPhase.Attention -> R.string.attention_title to R.string.attention_detail
        }
        title.setText(texts.first)
        detail.setText(texts.second)
        target.text = if (busy && address.isEmpty()) activity.getString(R.string.developer_session) else if (hasInvitation) activity.getString(R.string.target_address, address) else activity.getString(R.string.target_empty)
        destination.visibility = if (hasInvitation) View.VISIBLE else View.GONE
        targetHint.setText(if (hasInvitation) R.string.target_ready else R.string.target_hint)
        if (busy) targetHint.setText(if (phase == SharingPhase.Authorizing || phase == SharingPhase.Connecting) R.string.connecting_detail else R.string.sharing_detail)
        primary.setText(when {
            phase == SharingPhase.Stopping -> R.string.stopping_action
            phase == SharingPhase.Cancelling -> R.string.cancelling_title
            phase == SharingPhase.Authorizing -> R.string.cancel_sharing
            busy -> R.string.stop_sharing
            hasInvitation -> R.string.start_sharing
            else -> R.string.connect_computer
        })
        primary.isEnabled = phase != SharingPhase.Stopping && phase != SharingPhase.Cancelling
        primary.alpha = if (primary.isEnabled) 1f else .55f
        change.visibility = if (hasInvitation && !busy) View.VISIBLE else View.GONE
        paste.visibility = if (!busy && !hasInvitation) View.VISIBLE else View.GONE
        val canUnmute = phase == SharingPhase.Sharing || phase == SharingPhase.Silent || phase == SharingPhase.Reconnecting
        unmute.visibility = if (canUnmute && mutedSending) View.VISIBLE else View.GONE
        message.visibility = if (phase == SharingPhase.Attention || mutedSending) View.VISIBLE else View.GONE
        message.text = if (phase == SharingPhase.Attention) activity.sharingError(rawMessage) else if (mutedSending) activity.getString(R.string.sender_muted) else ""
    }

    private fun showHelp() {
        val contents = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(10), dp(24), dp(16))
            addView(label(activity.getString(R.string.help_detail), 14, muted))
            addView(Switch(activity).apply {
                setText(R.string.phone_audio)
                setTextColor(ink)
                minHeight = dp(56)
                isChecked = phoneAudio
                isEnabled = !active
                setOnCheckedChangeListener { _, checked -> phoneAudio = checked; onPhoneAudio(checked) }
            }, full(16))
            addView(label(activity.getString(R.string.phone_audio_hint), 12, muted))
            addView(button(R.string.language, false) { AppLanguage.choose(activity, !active) }, full(12))
        }
        val dialog = AlertDialog.Builder(activity).setTitle(R.string.help_title)
            .setView(ScrollView(activity).apply { addView(contents) })
            .setPositiveButton(R.string.close, null)
            .setNeutralButton(R.string.developer_tools) { _, _ -> onTools() }
            .create()
        dialog.show()
    }

    private fun label(text: String, size: Int, color: Int, bold: Boolean = false) = TextView(activity).apply {
        this.text = text
        textSize = size.toFloat()
        setTextColor(color)
        if (bold) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        setLineSpacing(dp(3).toFloat(), 1f)
    }

    private fun button(text: Int, filled: Boolean, click: () -> Unit) = Button(activity).apply {
        setText(text)
        isAllCaps = false
        textSize = 15f
        minHeight = dp(52)
        setTextColor(if (filled) (if (dark) Color.parseColor("#102D23") else Color.WHITE) else accent)
        backgroundTintList = null
        background = RippleDrawable(ColorStateList.valueOf(soft), rounded(if (filled) accent else Color.TRANSPARENT, 14), rounded(Color.WHITE, 14))
        stateListAnimator = null
        elevation = 0f
        setPadding(dp(16), dp(12), dp(16), dp(12))
        setOnClickListener { click() }
    }
    private fun full(top: Int = 0) = LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(top) }
    private fun dp(value: Int) = (value * activity.resources.displayMetrics.density).toInt()
    private fun rounded(color: Int, radius: Int) = GradientDrawable().apply { setColor(color); cornerRadius = dp(radius).toFloat() }
}
