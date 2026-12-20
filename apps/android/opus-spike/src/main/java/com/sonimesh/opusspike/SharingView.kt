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
import android.widget.ImageButton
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
    private val onMuted: (Boolean) -> Unit,
    private val onCopyAddress: (String) -> Unit,
    private val onForget: () -> Unit,
    private val onSettings: () -> Unit,
) {
    private val dark = activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    private val ink = Color.parseColor(if (dark) "#E7EFEB" else "#17211E")
    private val muted = Color.parseColor(if (dark) "#98AAA3" else "#63716C")
    private val surface = Color.parseColor(if (dark) "#18221E" else "#FFFFFF")
    private val surfaceSoft = Color.parseColor(if (dark) "#1E2925" else "#F4F7F5")
    private val canvas = Color.parseColor(if (dark) "#101714" else "#EEF1EF")
    private val accent = Color.parseColor(if (dark) "#5CCFB4" else "#0C7A69")
    private val soft = Color.parseColor(if (dark) "#1D3A32" else "#E3F2ED")
    private val attention = Color.parseColor(if (dark) "#E8BD7E" else "#9A5A12")
    private val attentionSurface = Color.parseColor(if (dark) "#3A2E1B" else "#FFF2DC")
    private val onAccent = Color.parseColor(if (dark) "#0B2A22" else "#FFFFFF")
    private val root = LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        val gutter = if (activity.resources.configuration.screenWidthDp >= 600) 64 else 20
        setPadding(dp(gutter), dp(8), dp(gutter), dp(16))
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
    private val title = label("", 18, ink, true)
    private val detail = label("", 14, muted)
    private val target = label("", 14, ink, true)
    private val targetHint = label("", 13, muted)
    private val message = label("", 14, muted)
    private val primary = button(R.string.connect_computer, true, onPrimary)
    private val paste = button(R.string.paste_invitation, false, onPaste)
    private val change = button(R.string.change_computer, false, onScan)
    private var mutedSending = false
    private val muteToggle = button(R.string.mute_sender, false) { onMuted(!mutedSending) }
    private val forget = button(R.string.forget_computer, false, onForget)
    private val settings = button(R.string.open_app_settings, false, onSettings)
    private val destination = LinearLayout(activity)
    private val statusIcon = ImageView(activity).apply {
        setImageResource(R.drawable.ic_computer)
        imageTintList = ColorStateList.valueOf(accent)
        setPadding(dp(8), dp(8), dp(8), dp(8))
        background = rounded(soft, 10)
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
    private var currentAddress = ""
    private var helpPhoneAudio: Switch? = null
    private var updatingPhoneAudio = false
    private var renderedPhase: SharingPhase? = null

    init {
        val header = LinearLayout(activity).apply { gravity = Gravity.CENTER_VERTICAL }
        val brand = ImageView(activity).apply {
            setImageResource(R.drawable.ic_brand_mark)
            scaleType = ImageView.ScaleType.FIT_CENTER
            contentDescription = null
        }
        header.addView(brand, LinearLayout.LayoutParams(dp(30), dp(30)).apply { marginEnd = dp(9) })
        header.addView(label(activity.getString(R.string.app_name), 15, ink, true), LinearLayout.LayoutParams(0, -2, 1f))
        header.addView(ImageButton(activity).apply {
            contentDescription = activity.getString(R.string.language)
            setImageResource(R.drawable.ic_globe)
            imageTintList = ColorStateList.valueOf(muted)
            background = RippleDrawable(ColorStateList.valueOf(if (dark) 0x2473D6B8 else 0x24087968), rounded(Color.TRANSPARENT, 8), rounded(surface, 8))
            scaleType = ImageView.ScaleType.CENTER
            setPadding(dp(12), dp(12), dp(12), dp(12))
            stateListAnimator = null
            setOnClickListener { AppLanguage.choose(activity, !active) }
        }, LinearLayout.LayoutParams(dp(44), dp(44)))
        root.addView(header, full())
        val hero = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(16))
            background = rounded(surface, 14)
        }
        val statusHeading = LinearLayout(activity).apply {
            gravity = Gravity.CENTER_VERTICAL
        }
        statusHeading.addView(statusVisual, LinearLayout.LayoutParams(dp(38), dp(38)).apply { marginEnd = dp(10) })
        val statusCopy = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        title.gravity = Gravity.START
        title.isAccessibilityHeading = true
        title.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        detail.gravity = Gravity.START
        statusCopy.addView(title, full())
        statusCopy.addView(detail, full(3))
        statusHeading.addView(statusCopy, LinearLayout.LayoutParams(0, -2, 1f))
        hero.addView(statusHeading)
        destination.apply {
            orientation = LinearLayout.VERTICAL
            background = rounded(surfaceSoft, 9)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            isScreenReaderFocusable = true
            setOnClickListener { copyAddress() }
            setOnLongClickListener { copyAddress(); true }
        }
        target.setOnClickListener { copyAddress() }
        target.setOnLongClickListener { copyAddress(); true }
        destination.addView(label(activity.getString(R.string.target_caption), 10, muted, true))
        destination.addView(target, full(4))
        destination.addView(targetHint, full(3))
        hero.addView(destination, full(14))
        message.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        message.setPadding(dp(14), dp(12), dp(14), dp(12))
        hero.addView(message, full(16))
        hero.addView(primary, full(14))
        hero.addView(settings, full(6))
        hero.addView(muteToggle, full(6))
        hero.addView(paste, full(6))
        hero.addView(change, full(6))
        hero.addView(forget, full(6))
        root.addView(hero, full(10))
        val footer = LinearLayout(activity).apply { gravity = Gravity.BOTTOM }
        val helpButton = button(R.string.help_action, false) { showHelp() }
        footer.addView(helpButton, full())
        root.addView(footer, LinearLayout.LayoutParams(-1, 0, 1f))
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
        currentAddress = address
        updateText(target, if (busy && address.isEmpty()) activity.getString(R.string.developer_session) else if (hasInvitation || busy) activity.getString(R.string.target_address, address) else activity.getString(R.string.target_empty))
        destination.visibility = if (hasInvitation || busy) View.VISIBLE else View.GONE
        val copyable = (hasInvitation || busy) && address.isNotEmpty()
        destination.isClickable = copyable
        destination.isLongClickable = copyable
        target.isClickable = copyable
        target.isLongClickable = copyable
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
        forget.visibility = if (hasInvitation && !busy) View.VISIBLE else View.GONE
        paste.visibility = if (!busy && !hasInvitation) View.VISIBLE else View.GONE
        this.mutedSending = mutedSending
        val canToggleMute = phase == SharingPhase.Sharing || phase == SharingPhase.Silent || phase == SharingPhase.Reconnecting
        muteToggle.visibility = if (canToggleMute) View.VISIBLE else View.GONE
        updateText(muteToggle, activity.getString(if (mutedSending) R.string.unmute_sender else R.string.mute_sender))
        val showMuted = canToggleMute && mutedSending
        message.visibility = if (phase == SharingPhase.Attention || showMuted) View.VISIBLE else View.GONE
        updateText(message, if (phase == SharingPhase.Attention) activity.sharingError(rawMessage) else if (showMuted) activity.getString(R.string.sender_muted) else "")
    }

    private fun copyAddress() {
        if (currentAddress.isNotEmpty()) onCopyAddress(currentAddress)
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
