package org.gozaltech.speakingmouse.tts

internal object Native {
    init {
        System.loadLibrary("spmandroid")
    }

    @JvmStatic external fun version(): String

    @JvmStatic external fun voices(): String

    @JvmStatic external fun settings(): String

    @JvmStatic external fun checkDictionary(text: String): Int

    @JvmStatic external fun open(pack: ByteArray): Long

    @JvmStatic external fun close(engine: Long)

    @JvmStatic external fun stop(engine: Long)

    @JvmStatic external fun speak(engine: Long, text: String, ssml: Boolean, settings: String, speechRate: Int, buffer: ByteArray, callback: SpeechCallback): Boolean

    @JvmStatic external fun addDictionary(engine: Long, text: String): Int

    @JvmStatic external fun clearDictionaries(engine: Long)
}
