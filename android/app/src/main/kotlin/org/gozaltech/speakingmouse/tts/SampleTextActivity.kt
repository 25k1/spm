package org.gozaltech.speakingmouse.tts

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.speech.tts.TextToSpeech

class SampleTextActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val language = intent.getStringExtra("language")
        if (Speech.availability(language, intent.getStringExtra("country")) >= TextToSpeech.LANG_AVAILABLE) {
            setResult(TextToSpeech.LANG_AVAILABLE, Intent().putExtra("sampleText", getString(R.string.sample_text)))
        } else {
            setResult(TextToSpeech.LANG_NOT_SUPPORTED)
        }
        finish()
    }
}
