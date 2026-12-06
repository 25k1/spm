package org.gozaltech.speakingmouse.tts

interface SpeechCallback {
    fun audio(length: Int): Boolean

    fun mark(name: String, sample: Long)

    fun word(sample: Long, start: Int, end: Int)
}
