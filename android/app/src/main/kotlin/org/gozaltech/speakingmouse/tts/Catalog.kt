package org.gozaltech.speakingmouse.tts

data class VoiceEntry(val index: Int, val id: String, val name: String) {
    val androidName: String get() = "ru-RU-x-$id"
}

enum class SettingKind { INTEGER, BOOLEAN, VOICE }

data class SettingEntry(
    val name: String,
    val kind: SettingKind,
    val minimum: Int,
    val maximum: Int,
    val default: Int?,
    val description: String,
)

object Catalog {
    const val SAMPLE_RATE = 22050
    val HIDDEN = setOf("voice", "speed", "tune", "tempo")

    val voices: List<VoiceEntry> by lazy { parseVoices(Native.voices()) }
    val settings: List<SettingEntry> by lazy { parseSettings(Native.settings()) }
    val adjustable: List<SettingEntry> get() = settings.filter { it.name !in HIDDEN }
    val defaultVoice: Int get() = settings.first { it.kind == SettingKind.VOICE }.default ?: 0

    fun voiceByAndroidName(name: String?): VoiceEntry? = voices.firstOrNull { it.androidName == name }

    fun parseVoices(text: String): List<VoiceEntry> =
        text.lines().filter { it.isNotEmpty() }.mapIndexed { index, line ->
            val (id, name) = line.split('\t', limit = 2)
            VoiceEntry(index, id, name)
        }

    fun parseSettings(text: String): List<SettingEntry> =
        text.lines().filter { it.isNotEmpty() }.map { line ->
            val (name, kind, minimum, maximum, default, description) = line.split('\t', limit = 6)
            SettingEntry(name, SettingKind.valueOf(kind.uppercase()), minimum.toInt(), maximum.toInt(), default.toIntOrNull(), description)
        }

    private operator fun <T> List<T>.component6(): T = this[5]
}
