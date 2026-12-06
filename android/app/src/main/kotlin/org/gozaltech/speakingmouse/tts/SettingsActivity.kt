package org.gozaltech.speakingmouse.tts

import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge

class SettingsActivity : ComponentActivity() {
    private var speaker: TextToSpeech? = null
    private lateinit var model: SettingsModel

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        model = SettingsModel(applicationContext)
        setContent {
            SpeakingMouseTheme {
                SettingsScreen(model, onListen = ::listen)
            }
        }
    }

    override fun onDestroy() {
        speaker?.shutdown()
        super.onDestroy()
    }

    private fun listen() {
        val current = speaker
        if (current != null) {
            say(current)
            return
        }
        speaker = TextToSpeech(this, { result -> if (result == TextToSpeech.SUCCESS) speaker?.let(::say) }, packageName)
    }

    private fun say(speaker: TextToSpeech) {
        val wanted = Catalog.voices[EnginePreferences(this).voice].androidName
        speaker.voices?.firstOrNull { it.name == wanted }?.let { speaker.voice = it }
        val text = model.textToSpeak()
        speaker.setOnUtteranceProgressListener(Highlighter(text))
        speaker.speak(text, TextToSpeech.QUEUE_FLUSH, null, SAMPLE)
    }

    private inner class Highlighter(private val text: String) : UtteranceProgressListener() {
        private fun show(range: IntRange?) = runOnUiThread { model.spoken = range?.takeIf { model.previewText() == text } }

        override fun onStart(utteranceId: String?) = Unit

        override fun onRangeStart(utteranceId: String?, start: Int, end: Int, frame: Int) = show(start until end)

        override fun onDone(utteranceId: String?) = show(null)

        override fun onStop(utteranceId: String?, interrupted: Boolean) = show(null)

        @Deprecated("Deprecated in Java")
        override fun onError(utteranceId: String?) = show(null)
    }

    private companion object {
        const val SAMPLE = "sample"
    }
}
