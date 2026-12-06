package org.gozaltech.speakingmouse.tts

import android.speech.tts.TextToSpeech

object Speech {
    const val NORMAL = 100
    private const val NEUTRAL_TUNE = 50
    private const val TOP_TUNE = 100

    fun tune(pitch: Int): Int = ((pitch * NEUTRAL_TUNE + NORMAL / 2) / NORMAL).coerceIn(0, TOP_TUNE)

    fun settingsText(values: Map<String, Int>, voice: Int, pitch: Int): String = buildString {
        append("voice=").append(voice).append('\n')
        for ((name, value) in values.toSortedMap()) {
            if (name != "voice" && name != "tune") {
                append(name).append('=').append(value).append('\n')
            }
        }
        if (pitch != NORMAL) {
            append("tune=").append(tune(pitch)).append('\n')
        }
    }

    fun isSsml(text: String): Boolean = text.trimStart().startsWith("<speak", ignoreCase = true)

    fun availability(language: String?, country: String?): Int {
        val russian = language.equals("rus", ignoreCase = true) || language.equals("ru", ignoreCase = true)
        return when {
            !russian -> TextToSpeech.LANG_NOT_SUPPORTED
            country.isNullOrEmpty() -> TextToSpeech.LANG_AVAILABLE
            country.equals("RUS", ignoreCase = true) || country.equals("RU", ignoreCase = true) -> TextToSpeech.LANG_COUNTRY_AVAILABLE
            else -> TextToSpeech.LANG_AVAILABLE
        }
    }
}
