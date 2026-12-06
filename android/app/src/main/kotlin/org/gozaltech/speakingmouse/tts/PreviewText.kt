package org.gozaltech.speakingmouse.tts

import android.content.Context
import androidx.core.content.edit

class PreviewText(private val context: Context) {
    private val preferences = context.getSharedPreferences(NAME, Context.MODE_PRIVATE)

    var text: String
        get() = preferences.getString(TEXT, null) ?: context.getString(R.string.sample_text)
        set(value) = preferences.edit { putString(TEXT, value) }

    fun clear() = preferences.edit { clear() }

    private companion object {
        const val NAME = "preview"
        const val TEXT = "text"
    }
}
