package org.gozaltech.speakingmouse.tts

import android.content.Context
import androidx.core.content.edit

class EnginePreferences(context: Context) {
    private val preferences = context.getSharedPreferences(NAME, Context.MODE_PRIVATE)

    var voice: Int
        get() = preferences.getInt(VOICE, Catalog.defaultVoice).takeIf { it in Catalog.voices.indices } ?: Catalog.defaultVoice
        set(value) = preferences.edit { putInt(VOICE, value) }

    operator fun get(name: String): Int? = if (preferences.contains(name)) preferences.getInt(name, 0) else null

    operator fun set(name: String, value: Int?) {
        preferences.edit { if (value == null) remove(name) else putInt(name, value) }
    }

    fun values(): Map<String, Int> =
        Catalog.adjustable.mapNotNull { setting -> this[setting.name]?.takeIf { it in setting.minimum..setting.maximum }?.let { setting.name to it } }.toMap()

    fun clear() = preferences.edit { clear() }

    private companion object {
        const val NAME = "engine"
        const val VOICE = "voice"
    }
}
