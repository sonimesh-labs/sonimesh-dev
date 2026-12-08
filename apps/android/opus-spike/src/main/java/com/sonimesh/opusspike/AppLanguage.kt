package com.sonimesh.opusspike

import android.app.Activity
import android.app.AlertDialog
import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.os.Build
import android.os.LocaleList

internal object AppLanguage {
    private val tags = listOf("", "en", "zh-Hans", "zh-Hant", "ja", "ko", "es", "pt-BR")
    private val names = listOf("", "English", "简体中文", "繁體中文", "日本語", "한국어", "Español", "Português (Brasil)")
    private fun preferences(context: Context) = context.getSharedPreferences("language", Context.MODE_PRIVATE)

    fun wrap(context: Context): Context {
        val tag = preferences(context).getString("tag", "").orEmpty()
        if (Build.VERSION.SDK_INT >= 33) {
            if (tag.isNotEmpty()) {
                val manager = context.getSystemService(LocaleManager::class.java)
                if (manager.applicationLocales.isEmpty) manager.applicationLocales = LocaleList.forLanguageTags(tag)
                preferences(context).edit().remove("tag").apply()
            }
            return context
        }
        if (tag.isEmpty()) return context
        return context.createConfigurationContext(Configuration().apply {
            setLocales(LocaleList.forLanguageTags(tag))
        })
    }

    fun choose(activity: Activity, canChange: Boolean) {
        val dark = activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        val builder = AlertDialog.Builder(activity, if (dark) android.R.style.Theme_Material_Dialog_Alert else android.R.style.Theme_Material_Light_Dialog_Alert)
        if (!canChange) {
            builder.setMessage(R.string.language_busy).setPositiveButton(R.string.close, null).show()
            return
        }
        val current = if (Build.VERSION.SDK_INT >= 33) activity.getSystemService(LocaleManager::class.java).applicationLocales.toLanguageTags()
            else preferences(activity).getString("tag", "").orEmpty()
        val labels = names.toMutableList().apply { this[0] = activity.getString(R.string.language_system) }
        builder.setTitle(R.string.language)
            .setSingleChoiceItems(labels.toTypedArray(), tags.indexOf(current).coerceAtLeast(0)) { dialog, index ->
                dialog.dismiss()
                if (tags[index] == current) return@setSingleChoiceItems
                if (Build.VERSION.SDK_INT >= 33) {
                    activity.getSystemService(LocaleManager::class.java).applicationLocales = LocaleList.forLanguageTags(tags[index])
                } else {
                    preferences(activity).edit().putString("tag", tags[index]).apply()
                    activity.recreate()
                }
            }.setNegativeButton(R.string.close, null).show()
    }
}
