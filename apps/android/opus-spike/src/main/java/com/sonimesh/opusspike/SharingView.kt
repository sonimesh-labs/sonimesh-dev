package com.sonimesh.opusspike

import android.app.Activity
import android.app.AlertDialog
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.text.LineBreaker
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.widget.Button
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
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
    private val onSettings: () -> Unit,
) {
    private val dark = activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    private val ink = Color.parseColor(if (dark) "#E4EEEA" else "#182C29")
    private val muted = Color.parseColor(if (dark) "#A5B8AF" else "#60706B")
    private val surface = Color.parseColor(if (dark) "#1B2723" else "#FFFFFF")
    private val canvas = Color.parseColor(if (dark) "#121B19" else "#F3F6F4")
    private val accent = Color.parseColor(if (dark) "#73D6B8" else "#087968")
    private val soft = Color.parseColor(if (dark) "#263D34" else "#E5F3ED")
    private val attention = Color.parseColor(if (dark) "#F2D4A4" else "#895016")
    private val attentionSurface = Color.parseColor(if (dark) "#3F321F" else "#FFF0DC")
    private val onAccent = Color.parseColor(if (dark) "#102D23" else "#FFFFFF")
    private val root = LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        val gutter = if (activity.resources.configuration.screenWidthDp >= 600) 64 else 20
        setPadding(dp(gutter), dp(16), dp(gutter), dp(24))
    }
    val view = ScrollView(activity).apply {
        isFillViewport = true
        setBackgroundColor(canvas)
        addView(root)
        setOnApplyWindowInsetsListener { v, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            val lightBars = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            v.windowInsetsController?.setSystemBarsAppearance(if (dark) 0 else lightBars, lightBars)
            insets
        }
    }
    private val title = label("", 24, ink, true)
    private val detail = label("", 15, muted)
    private val target = label("", 17, ink, true)
    private val targetHint = label("", 13, muted)
    private val message = label("", 14, muted)
    private val primary = button(R.string.connect_computer, true, onPrimary)
    private val paste = button(R.string.paste_invitation, false, onPaste)
    private val change = button(R.string.change_computer, false, onScan)
    private val unmute = button(R.string.unmute_sender, false, onUnmute)
    private val settings = button(R.string.open_app_settings, false, onSettings)
    private val destination = LinearLayout(activity)
    private val statusIcon = ImageView(activity).apply {
        setImageResource(R.drawable.ic_computer)
        imageTintList = ColorStateList.valueOf(accent)
        setPadding(dp(14), dp(14), dp(14), dp(14))
        background = rounded(soft, 18)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private val progress = ProgressBar(activity).apply {
        indeterminateTintList = ColorStateList.valueOf(accent)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private val statusVisual = android.widget.FrameLayout(activity).apply {
        addView(statusIcon, android.widget.FrameLayout.LayoutParams(-1, -1))
        addView(progress, android.widget.FrameLayout.LayoutParams(dp(32), dp(32), Gravity.CENTER))
    }
    private var phoneAudio = false
    private var active = false
    private var helpPhoneAudio: Switch? = null
    private var updatingPhoneAudio = false
    private var renderedPhase: SharingPhase? = null

    init {
        val header = LinearLayout(activity).apply {
            gravity = Gravity.CENTER_VERTICAL
            if (activity.resources.configuration.fontScale >= 1.5f) orientation = LinearLayout.VERTICAL
        }
        header.addView(label(activity.getString(R.string.app_name), 20, ink, true), if (header.orientation == LinearLayout.HORIZONTAL) LinearLayout.LayoutParams(0, -2, 1f) else full())
        header.addView(label(activity.getString(R.string.experimental), 12, muted))
        root.addView(header)
        val hero = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(20), dp(24), dp(20), dp(20))
            background = rounded(surface, 20)
        }
        hero.addView(statusVisual, LinearLayout.LayoutParams(dp(60), dp(60)).apply { bottomMargin = dp(16) })
        title.gravity = Gravity.CENTER
        title.isAccessibilityHeading = true
        title.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        detail.gravity = Gravity.CENTER
        hero.addView(title, full())
        hero.addView(detail, full(8))
        destination.apply {
            orientation = LinearLayout.VERTICAL
            background = rounded(soft, 14)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            isScreenReaderFocusable = true
        }
        destination.addView(label(activity.getString(R.string.target_caption), 11, muted, true))
        destination.addView(target, full(8))
        destination.addView(targetHint, full(6))
        hero.addView(destination, full(20))
        message.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        message.setPadding(dp(14), dp(12), dp(14), dp(12))
        hero.addView(message, full(16))
        hero.addView(primary, full(20))
        hero.addView(settings, full(8))
        hero.addView(unmute, full(8))
        hero.addView(paste, full(8))
        hero.addView(change, full(8))
        root.addView(hero, full(20))
        val footer = LinearLayout(activity).apply {
            gravity = Gravity.CENTER_VERTICAL
            if (activity.resources.configuration.fontScale >= 1.3f || activity.resources.configuration.screenWidthDp < 360) orientation = LinearLayout.VERTICAL
        }
        val helpButton = button(R.string.help_action, false) { showHelp() }
        val languageButton = button(R.string.language, false) { AppLanguage.choose(activity, !active) }
        if (footer.orientation == LinearLayout.HORIZONTAL) {
            footer.addView(helpButton, LinearLayout.LayoutParams(0, -2, 1f))
            footer.addView(languageButton, LinearLayout.LayoutParams(0, -2, 1f).apply { marginStart = dp(8) })
        } else {
            footer.addView(helpButton, full())
            footer.addView(languageButton, full(8))
        }
        root.addView(footer, full(12))
        root.addView(label(activity.getString(R.string.lab_notice), 12, muted).apply { gravity = Gravity.CENTER }, full(8))
    }

    fun render(phase: SharingPhase, hasInvitation: Boolean, address: String, rawMessage: String, busy: Boolean, mutedSending: Boolean, phonePlayback: Boolean) {
        active = busy
        phoneAudio = phonePlayback
        helpPhoneAudio?.let { toggle ->
            updatingPhoneAudio = true
            toggle.isChecked = phoneAudio
            toggle.isEnabled = !active
            updatingPhoneAudio = false
        }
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
        updateText(title, activity.getString(texts.first))
        updateText(detail, activity.getString(texts.second))
        if (renderedPhase != phase) {
            val transitioning = phase == SharingPhase.Authorizing || phase == SharingPhase.Cancelling || phase == SharingPhase.Connecting || phase == SharingPhase.Stopping || phase == SharingPhase.Reconnecting
            progress.visibility = if (transitioning) View.VISIBLE else View.GONE
            statusIcon.visibility = if (transitioning) View.INVISIBLE else View.VISIBLE
            val needsAttention = phase == SharingPhase.Attention || phase == SharingPhase.Silent || phase == SharingPhase.Reconnecting
            statusIcon.imageTintList = ColorStateList.valueOf(if (needsAttention) attention else accent)
            statusIcon.background = rounded(if (needsAttention) attentionSurface else soft, 18)
            message.setTextColor(if (phase == SharingPhase.Attention) attention else ink)
            message.background = rounded(if (phase == SharingPhase.Attention) attentionSurface else soft, 12)
            renderedPhase = phase
        }
        updateText(target, if (busy && address.isEmpty()) activity.getString(R.string.developer_session) else if (hasInvitation || busy) activity.getString(R.string.target_address, address) else activity.getString(R.string.target_empty))
        destination.visibility = if (hasInvitation || busy) View.VISIBLE else View.GONE
        updateText(targetHint, activity.getString(if (hasInvitation) R.string.target_ready else R.string.target_hint))
        targetHint.visibility = if (busy) View.GONE else View.VISIBLE
        updateText(primary, activity.getString(when {
            phase == SharingPhase.Stopping -> R.string.stopping_action
            phase == SharingPhase.Cancelling -> R.string.cancelling_title
            phase == SharingPhase.Authorizing -> R.string.cancel_sharing
            busy -> R.string.stop_sharing
            hasInvitation -> R.string.start_sharing
            else -> R.string.connect_computer
        }))
        primary.isEnabled = phase != SharingPhase.Stopping && phase != SharingPhase.Cancelling
        primary.alpha = if (primary.isEnabled) 1f else .55f
        settings.visibility = if (!busy && phase == SharingPhase.Attention && sharingPermission(rawMessage) != null) View.VISIBLE else View.GONE
        change.visibility = if (hasInvitation && !busy) View.VISIBLE else View.GONE
        paste.visibility = if (!busy && !hasInvitation) View.VISIBLE else View.GONE
        val canUnmute = phase == SharingPhase.Sharing || phase == SharingPhase.Silent || phase == SharingPhase.Reconnecting
        unmute.visibility = if (canUnmute && mutedSending) View.VISIBLE else View.GONE
        val showMuted = canUnmute && mutedSending
        message.visibility = if (phase == SharingPhase.Attention || showMuted) View.VISIBLE else View.GONE
        updateText(message, if (phase == SharingPhase.Attention) activity.sharingError(rawMessage) else if (showMuted) activity.getString(R.string.sender_muted) else "")
    }

    private fun showHelp() {
        val theme = if (dark) android.R.style.Theme_Material_Dialog_Alert else android.R.style.Theme_Material_Light_Dialog_Alert
        val builder = AlertDialog.Builder(activity, theme)
        val contents = LinearLayout(builder.context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(10), dp(24), dp(16))
            addView(label(activity.getString(R.string.help_detail), 14, muted))
            addView(Switch(builder.context).apply {
                helpPhoneAudio = this
                setText(R.string.phone_audio)
                setTextColor(ink)
                minHeight = dp(56)
                isChecked = phoneAudio
                isEnabled = !active
                setOnCheckedChangeListener { _, checked ->
                    if (!updatingPhoneAudio && !active) {
                        phoneAudio = checked
                        onPhoneAudio(checked)
                    }
                }
            }, full(16))
            addView(label(activity.getString(R.string.phone_audio_hint), 12, muted))
        }
        val dialog = builder.setTitle(R.string.help_title)
            .setView(ScrollView(builder.context).apply { addView(contents) })
            .setPositiveButton(R.string.close, null)
            .create()
        dialog.setOnDismissListener { helpPhoneAudio = null }
        contents.addView(button(R.string.developer_tools, false) { dialog.dismiss(); onTools() }, full(16))
        dialog.show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(accent)
    }

    private fun label(text: String, size: Int, color: Int, bold: Boolean = false) = TextView(activity).apply {
        this.text = text
        textSize = size.toFloat()
        setTextColor(color)
        if (bold) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        setLineSpacing(dp(3).toFloat(), 1f)
        breakStrategy = LineBreaker.BREAK_STRATEGY_HIGH_QUALITY
    }

    private fun updateText(view: TextView, text: String) {
        if (view.text.toString() != text) view.text = text
    }

    private fun button(text: Int, filled: Boolean, click: () -> Unit) = Button(activity).apply {
        setText(text)
        isAllCaps = false
        setSingleLine(false)
        ellipsize = null
        textSize = 15f
        minHeight = dp(52)
        setTextColor(if (filled) onAccent else accent)
        backgroundTintList = null
        val ripple = ColorStateList.valueOf(if (filled) (if (dark) 0x24102D23 else 0x24FFFFFF) else (if (dark) 0x2473D6B8 else 0x24087968))
        background = RippleDrawable(ripple, rounded(if (filled) accent else Color.TRANSPARENT, 14), rounded(Color.WHITE, 14))
        stateListAnimator = null
        elevation = 0f
        setPadding(dp(16), dp(12), dp(16), dp(12))
        setOnClickListener { click() }
    }
    private fun full(top: Int = 0) = LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(top) }
    private fun dp(value: Int) = (value * activity.resources.displayMetrics.density).toInt()
    private fun rounded(color: Int, radius: Int) = GradientDrawable().apply { setColor(color); cornerRadius = dp(radius).toFloat() }
}
