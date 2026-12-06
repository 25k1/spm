package org.gozaltech.speakingmouse.tts

import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.util.Collections
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(AndroidJUnit4::class)
class EngineTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private val preferences = EnginePreferences(context)
    private val dictionaries = File(context.filesDir, Dictionaries.FOLDER)
    private lateinit var speaker: TextToSpeech
    private val ranges = Collections.synchronizedList(mutableListOf<Triple<Int, Int, Int>>())

    @Before
    fun connect() {
        preferences.clear()
        preferences["fresh"] = 1
        dictionaries.deleteRecursively()
        val ready = CountDownLatch(1)
        var status = TextToSpeech.ERROR
        speaker = TextToSpeech(context, { status = it; ready.countDown() }, context.packageName)
        assertTrue(ready.await(30, TimeUnit.SECONDS))
        assertEquals(TextToSpeech.SUCCESS, status)
    }

    @After
    fun disconnect() {
        speaker.shutdown()
        preferences.clear()
        dictionaries.deleteRecursively()
    }

    private fun synthesize(text: String, voice: String = "ru-RU-x-petrovich", rate: Float = 1f, pitch: Float = 1f): ByteArray {
        speaker.voice = speaker.voices.first { it.name == voice }
        speaker.setSpeechRate(rate)
        speaker.setPitch(pitch)
        val file = File(context.cacheDir, "speech.wav")
        file.delete()
        val done = CountDownLatch(1)
        var failed = false
        ranges.clear()
        speaker.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String?) = Unit

            override fun onRangeStart(utteranceId: String?, start: Int, end: Int, frame: Int) {
                ranges += Triple(start, end, frame)
            }

            override fun onDone(utteranceId: String?) = done.countDown()

            @Deprecated("Deprecated in Java")
            override fun onError(utteranceId: String?) {
                failed = true
                done.countDown()
            }
        })
        assertEquals(TextToSpeech.SUCCESS, speaker.synthesizeToFile(text, Bundle(), file, "speech"))
        assertTrue(done.await(120, TimeUnit.SECONDS))
        assertFalse(failed)
        return samples(file.readBytes())
    }

    private fun samples(wave: ByteArray): ByteArray {
        val buffer = ByteBuffer.wrap(wave).order(ByteOrder.LITTLE_ENDIAN)
        assertEquals("RIFF", String(wave, 0, 4, Charsets.US_ASCII))
        assertEquals(Catalog.SAMPLE_RATE, buffer.getInt(24))
        var at = 12
        while (at + 8 <= wave.size) {
            val size = buffer.getInt(at + 4)
            if (String(wave, at, 4, Charsets.US_ASCII) == "data") {
                return wave.copyOfRange(at + 8, minOf(wave.size, at + 8 + size))
            }
            at += 8 + size
        }
        error("no data chunk")
    }

    private fun asset(name: String): List<String> = instrumentation.context.assets.open(name).bufferedReader().readLines()

    @Test
    fun voicesAndLanguages() {
        val voices = speaker.voices.sortedBy { it.name }
        val last = Catalog.voices.last()
        assertEquals(Catalog.voices.size, voices.size)
        assertTrue(voices.all { it.locale == Locale.forLanguageTag("ru-RU") && !it.isNetworkConnectionRequired })
        assertTrue(voices.any { it.name == last.androidName })
        assertEquals(TextToSpeech.LANG_COUNTRY_AVAILABLE, speaker.isLanguageAvailable(Locale.forLanguageTag("ru-RU")))
        assertEquals(TextToSpeech.LANG_NOT_SUPPORTED, speaker.isLanguageAvailable(Locale.forLanguageTag("en-US")))
        preferences.voice = last.index
        assertTrue(speaker.setLanguage(Locale.forLanguageTag("ru-RU")) >= TextToSpeech.LANG_AVAILABLE)
        assertEquals(last.androidName, speaker.voice.name)
    }

    @Test
    fun goldenAudio() {
        val row = asset("audio.tsv")[1].split('\t')
        val text = JSONArray("[" + asset("texts.txt")[0] + "]").getString(0)
        val audio = synthesize(text, "ru-RU-x-${row[2]}")
        assertEquals(row[7].toInt(), audio.size / 2)
        assertEquals(row[8], MessageDigest.getInstance("SHA-256").digest(audio).joinToString("") { "%02x".format(it) })
    }

    @Test
    fun wordsReachTheAppAsRanges() {
        val text = "Мама мыла раму, а папа читал газету."
        val words = listOf("Мама", "мыла", "раму", "а", "папа", "читал", "газету")
        for (voice in listOf("ru-RU-x-petrovich", "ru-RU-x-${Catalog.voices.last().id}")) {
            val audio = synthesize(text, voice)
            val written = ranges.map { (frame, start, end) -> Triple(start, end, frame) }
            assertEquals("$voice $ranges", words, written.map { text.substring(it.first, it.second) })
            val frames = written.map { it.third }
            assertEquals(voice, frames.sorted().distinct(), frames)
            assertTrue(voice, frames.last() < audio.size / 2)
        }
        synthesize("<speak>$text</speak>")
        assertTrue(ranges.isEmpty())
        val heard = Collections.synchronizedList(mutableListOf<String>())
        val played = Collections.synchronizedList(mutableListOf<Int>())
        val done = CountDownLatch(1)
        speaker.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String?) = Unit

            override fun onRangeStart(utteranceId: String?, start: Int, end: Int, frame: Int) {
                heard += text.substring(start, end)
                played += frame
            }

            override fun onDone(utteranceId: String?) = done.countDown()

            @Deprecated("Deprecated in Java")
            override fun onError(utteranceId: String?) = done.countDown()
        })
        assertEquals(TextToSpeech.SUCCESS, speaker.speak(text, TextToSpeech.QUEUE_FLUSH, null, "played"))
        assertTrue(done.await(60, TimeUnit.SECONDS))
        assertEquals(words, heard.toList())
        assertEquals(heard.size, played.size)
        assertEquals(played.sorted().distinct(), played.toList())
    }

    @Test
    fun speechRateAndPitch() {
        preferences["trim"] = 0
        val text = "раз два три четыре пять шесть семь восемь девять десять"
        val normal = synthesize(text)
        val fast = synthesize(text, rate = 2f)
        assertTrue(fast.size.toDouble() / normal.size in 0.4..0.6)
        assertFalse(synthesize(text, pitch = 1.5f).contentEquals(normal))
        assertTrue(synthesize("<speak>$text</speak>").contentEquals(normal))
    }

    @Test
    fun settingsAndDictionaries() {
        val expected = synthesize("Привет.")
        Dictionaries(dictionaries).save("test.dic", "пока=привет")
        assertTrue(synthesize("Пока.").contentEquals(expected))
        preferences["dictionary"] = 0
        assertFalse(synthesize("Пока.").contentEquals(expected))
        preferences["dictionary"] = null
        preferences["volume"] = 50
        val quiet = synthesize("Привет.")
        assertEquals(expected.size, quiet.size)
        assertNotEquals(expected.toList(), quiet.toList())
    }

    @Test
    fun stopInterruptsSpeech() {
        val started = CountDownLatch(1)
        val stopped = CountDownLatch(1)
        var done = false
        speaker.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String?) = started.countDown()

            override fun onDone(utteranceId: String?) {
                done = true
            }

            override fun onStop(utteranceId: String?, interrupted: Boolean) = stopped.countDown()

            @Deprecated("Deprecated in Java")
            override fun onError(utteranceId: String?) = Unit
        })
        val long = "Раз два три четыре пять шесть семь восемь девять десять. ".repeat(30)
        assertEquals(TextToSpeech.SUCCESS, speaker.speak(long, TextToSpeech.QUEUE_FLUSH, null, "long"))
        assertTrue(started.await(30, TimeUnit.SECONDS))
        assertEquals(TextToSpeech.SUCCESS, speaker.stop())
        assertTrue(stopped.await(10, TimeUnit.SECONDS))
        assertFalse(done)
        assertTrue(synthesize("Привет.").isNotEmpty())
    }
}
