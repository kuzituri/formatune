package com.formatune.app.ui.settings

import android.app.Activity
import android.app.LocaleManager
import android.content.Context
import android.content.ContextWrapper
import android.content.res.Configuration
import android.os.Build
import android.os.LocaleList
import java.util.Locale

enum class AppLanguageMode(
    val prefValue: String,
    val languageTag: String?,
) {
    SYSTEM("system", null),
    JAPANESE("ja", "ja"),
    ENGLISH("en", "en"),
    ;

    companion object {
        fun fromPref(value: String?): AppLanguageMode =
            entries.firstOrNull { it.prefValue.equals(value, ignoreCase = true) } ?: SYSTEM

        fun fromLanguageTag(tag: String?): AppLanguageMode {
            val normalized = tag?.trim()?.lowercase().orEmpty()
            return when {
                normalized.isEmpty() -> SYSTEM
                normalized.startsWith("ja") -> JAPANESE
                normalized.startsWith("en") -> ENGLISH
                else -> SYSTEM
            }
        }
    }
}

object AppLanguageManager {
    private const val PREFS_NAME = "formatune_ui_prefs"
    private const val KEY_LANGUAGE = "app_language_mode"

    fun getCurrentMode(context: Context): AppLanguageMode {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val lm = context.getSystemService(LocaleManager::class.java)
            if (lm != null) {
                val locales = lm.applicationLocales
                return if (locales.isEmpty) {
                    AppLanguageMode.SYSTEM
                } else {
                    AppLanguageMode.fromLanguageTag(locales[0]?.toLanguageTag())
                }
            }
        }
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return AppLanguageMode.fromPref(prefs.getString(KEY_LANGUAGE, null))
    }

    fun setLanguageMode(context: Context, mode: AppLanguageMode) {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit().putString(KEY_LANGUAGE, mode.prefValue).commit()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val lm = context.getSystemService(LocaleManager::class.java)
            if (lm != null) {
                val targetList = if (mode.languageTag == null) {
                    LocaleList.getEmptyLocaleList()
                } else {
                    LocaleList.forLanguageTags(mode.languageTag)
                }
                if (lm.applicationLocales != targetList) {
                    lm.applicationLocales = targetList
                }
                return
            }
        }
        context.findActivity()?.recreate()
    }

    fun wrapContext(base: Context): Context {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return base
        }
        val prefs = base.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val mode = AppLanguageMode.fromPref(prefs.getString(KEY_LANGUAGE, null))
        val tag = mode.languageTag ?: return base

        val locale = Locale.forLanguageTag(tag)
        Locale.setDefault(locale)
        val config = Configuration(base.resources.configuration)
        config.setLocales(LocaleList(locale))
        return base.createConfigurationContext(config)
    }

    private tailrec fun Context.findActivity(): Activity? = when (this) {
        is Activity -> this
        is ContextWrapper -> baseContext?.findActivity()
        else -> null
    }
}
