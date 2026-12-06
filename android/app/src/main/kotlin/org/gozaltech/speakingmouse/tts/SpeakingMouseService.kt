package org.gozaltech.speakingmouse.tts

import android.media.AudioFormat
import android.speech.tts.SynthesisCallback
import android.speech.tts.SynthesisRequest
import android.speech.tts.TextToSpeech
import android.speech.tts.TextToSpeechService
import android.speech.tts.Voice
import android.util.Log
import java.io.File
import java.util.Locale

class SpeakingMouseService : TextToSpeechService() {
    @Volatile private var engine = 0L
    private var dictionarySignature = ""
    private val locale: Locale = Locale.forLanguageTag("ru-RU")

    private fun engine(): Long {
        if (engine == 0L) {
            engine = Native.open(assets.open(PACK).use { it.readBytes() })
        }
        loadDictionaries(engine)
        return engine
    }

    private fun loadDictionaries(engine: Long) {
        val dictionaries = Dictionaries(File(filesDir, Dictionaries.FOLDER))
        val signature = dictionaries.signature()
        if (signature == dictionarySignature) {
            return
        }
        Native.clearDictionaries(engine)
        for (file in dictionaries.list()) {
            try {
                Native.addDictionary(engine, file.readText())
            } catch (e: IllegalArgumentException) {
                Log.w(TAG, "${file.name}: ${e.message}")
            }
        }
        dictionarySignature = signature
    }

    override fun onDestroy() {
        if (engine != 0L) {
            Native.close(engine)
            engine = 0L
        }
        super.onDestroy()
    }

    override fun onIsLanguageAvailable(lang: String?, country: String?, variant: String?): Int = Speech.availability(lang, country)

    override fun onGetLanguage(): Array<String> = arrayOf("rus", "RUS", "")

    override fun onLoadLanguage(lang: String?, country: String?, variant: String?): Int = Speech.availability(lang, country)

    override fun onStop() {
        val current = engine
        if (current != 0L) {
            Native.stop(current)
        }
    }

    override fun onGetVoices(): List<Voice> =
        Catalog.voices.map { Voice(it.androidName, locale, Voice.QUALITY_NORMAL, Voice.LATENCY_VERY_LOW, false, emptySet()) }

    override fun onGetDefaultVoiceNameFor(lang: String?, country: String?, variant: String?): String? =
        if (Speech.availability(lang, country) >= TextToSpeech.LANG_AVAILABLE) Catalog.voices[EnginePreferences(this).voice].androidName else null

    override fun onIsValidVoiceName(voiceName: String?): Int = if (Catalog.voiceByAndroidName(voiceName) != null) TextToSpeech.SUCCESS else TextToSpeech.ERROR

    override fun onLoadVoice(voiceName: String?): Int = onIsValidVoiceName(voiceName)

    override fun onSynthesizeText(request: SynthesisRequest, callback: SynthesisCallback) {
        val text = request.charSequenceText?.toString() ?: ""
        val engine = engine()
        val preferences = EnginePreferences(this)
        val voice = Catalog.voiceByAndroidName(request.voiceName)?.index ?: preferences.voice
        val settings = Speech.settingsText(preferences.values(), voice, request.pitch)
        if (callback.start(Catalog.SAMPLE_RATE, AudioFormat.ENCODING_PCM_16BIT, 1) != TextToSpeech.SUCCESS) {
            return
        }
        val buffer = ByteArray(callback.maxBufferSize.coerceIn(2, BUFFER_SIZE) and 1.inv())
        val sink = object : SpeechCallback {
            override fun audio(length: Int): Boolean = callback.audioAvailable(buffer, 0, length) == TextToSpeech.SUCCESS

            override fun mark(name: String, sample: Long) = Unit

            override fun word(sample: Long, start: Int, end: Int) = callback.rangeStart(sample.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(), start, end)
        }
        val completed = try {
            Native.speak(engine, text, Speech.isSsml(text), settings, request.speechRate.coerceAtLeast(1), buffer, sink)
        } catch (e: IllegalArgumentException) {
            Log.w(TAG, "rejected: ${e.message}")
            callback.error(TextToSpeech.ERROR_INVALID_REQUEST)
            return
        }
        if (completed) {
            callback.done()
        }
    }

    private companion object {
        const val TAG = "SpeakingMouse"
        const val PACK = "speakingmouse.spmres"
        const val BUFFER_SIZE = 8192
    }
}
