package org.gozaltech.speakingmouse.tts

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.MessageDigest

class NativeTest {
    private val root = File(System.getProperty("spm.root") ?: "../..")
    private var engine = 0L

    @Before
    fun open() {
        engine = Native.open(File(root, "data/speakingmouse.spmres").readBytes())
    }

    @After
    fun close() {
        Native.close(engine)
    }

    private class Recorder(val buffer: ByteArray = ByteArray(5000), val onAudio: (Int) -> Boolean = { true }) : SpeechCallback {
        val out = ByteArrayOutputStream()
        val marks = mutableListOf<Pair<String, Long>>()
        val words = mutableListOf<Triple<Long, Int, Int>>()

        override fun audio(length: Int): Boolean {
            assertEquals(0, length % 2)
            out.write(buffer, 0, length)
            return onAudio(out.size())
        }

        override fun mark(name: String, sample: Long) {
            marks += name to sample
        }

        override fun word(sample: Long, start: Int, end: Int) {
            words += Triple(sample, start, end)
        }
    }

    private fun speak(text: String, settings: String, speechRate: Int = Speech.NORMAL, ssml: Boolean = false): ByteArray {
        val recorder = Recorder()
        assertTrue(Native.speak(engine, text, ssml, settings, speechRate, recorder.buffer, recorder))
        return recorder.out.toByteArray()
    }

    private fun attempt(engine: Long, text: String, settings: String = "", ssml: Boolean = false): String? =
        assertThrows(IllegalArgumentException::class.java) { Native.speak(engine, text, ssml, settings, Speech.NORMAL, ByteArray(64), Recorder()) }.message

    private val long = "Раз два три четыре пять шесть семь восемь девять десять. ".repeat(30)

    @Test
    fun wordsAreRangesOfTheText() {
        val text = "Ёж \uD834\uDD1E и NVDA, 25 кошек."
        Native.addDictionary(engine, "NVDA=эн вэ дэ а")
        val recorder = Recorder()
        assertTrue(Native.speak(engine, text, false, "fresh=1", Speech.NORMAL, recorder.buffer, recorder))
        assertEquals(listOf("Ёж", "и", "NVDA", "25", "кошек"), recorder.words.map { text.substring(it.second, it.third) })
        val samples = recorder.words.map { it.first }
        assertEquals(samples.sorted().distinct(), samples)
        assertTrue(samples.last() < recorder.out.size() / 2)
        val ssml = Recorder()
        assertTrue(Native.speak(engine, "<speak>$text</speak>", true, "fresh=1", Speech.NORMAL, ssml.buffer, ssml))
        assertTrue(ssml.words.isEmpty())
    }

    @Test
    fun catalogues() {
        assertTrue(Catalog.voices.size in 10..11)
        assertEquals(VoiceEntry(9, "captain", "Капитан"), Catalog.voices[9])
        assertEquals(Catalog.voices.size == 11, Catalog.voices.last() == VoiceEntry(10, "dictor", "Диктор"))
        assertEquals("ru-RU-x-mouse", Catalog.voices[4].androidName)
        assertEquals(Catalog.voices[2], Catalog.voiceByAndroidName("ru-RU-x-petrovich"))
        assertEquals(2, Catalog.defaultVoice)
        val rate = Catalog.settings.first { it.name == "rate" }
        assertEquals(SettingEntry("rate", SettingKind.INTEGER, 0, 100, null, rate.description), rate)
        assertEquals(1, Catalog.settings.first { it.name == "stress" }.default)
        assertTrue(Catalog.adjustable.none { it.name in Catalog.HIDDEN })
        assertTrue(Catalog.adjustable.any { it.name == "pauses" })
        assertEquals("0.1.0", Native.version())
    }

    @Test
    fun goldenAudio() {
        val row = File(root, "tests/golden/audio.tsv").readLines()[1].split('\t')
        val line = File(root, "tests/corpus/texts.txt").readLines()[0]
        assertTrue(!line.contains('\\'))
        val audio = speak(line.substring(1, line.length - 1), Speech.settingsText(emptyMap(), Catalog.voices.first { it.id == row[2] }.index, Speech.NORMAL))
        assertEquals(row[7].toInt(), audio.size / 2)
        val digest = MessageDigest.getInstance("SHA-256").digest(audio).joinToString("") { "%02x".format(it) }
        assertEquals(row[8], digest)
    }

    @Test
    fun speechRateAndSsml() {
        val text = "раз два три четыре пять шесть семь восемь девять десять"
        val normal = speak(text, "fresh=1\ntrim=0")
        val fast = speak(text, "fresh=1\ntrim=0", speechRate = 200)
        assertTrue(fast.size.toDouble() / normal.size in 0.4..0.6)
        assertTrue(speak("<speak>$text</speak>", "fresh=1\ntrim=0", ssml = true).contentEquals(normal))
    }

    @Test
    fun marks() {
        val recorder = Recorder()
        val ssml = "<speak><mark name=\"a\"/>раз два<mark name=\"b\"/> три<mark name=\"c\"/></speak>"
        assertTrue(Native.speak(engine, ssml, true, "fresh=1", Speech.NORMAL, recorder.buffer, recorder))
        assertEquals(listOf("a", "b", "c"), recorder.marks.map { it.first })
        val samples = recorder.marks.map { it.second }
        assertEquals(samples.sorted(), samples)
        assertTrue(samples.last() <= recorder.out.size() / 2)
    }

    @Test
    fun errors() {
        assertEquals("unknown setting pitch", attempt(engine, "раз", "pitch=1"))
        assertEquals("<speak> is not closed", attempt(engine, "<speak>", ssml = true))
        assertEquals("the buffer holds no sample", assertThrows(IllegalArgumentException::class.java) { Native.speak(engine, "раз", false, "", 100, ByteArray(1), Recorder()) }.message)
        assertEquals("line 1: expected word=replacement", assertThrows(IllegalArgumentException::class.java) { Native.checkDictionary("x") }.message)
        assertThrows(IllegalArgumentException::class.java) { Native.open(ByteArray(10)) }
        val closed = Native.open(File(root, "data/speakingmouse.spmres").readBytes())
        Native.close(closed)
        assertEquals("the engine is closed", attempt(closed, "раз"))
        Native.stop(closed)
        Native.close(closed)
    }

    @Test
    fun stopAndRefusal() {
        val stopped = Recorder { size -> if (size > 8000) Native.stop(engine); true }
        assertFalse(Native.speak(engine, long, false, "", 100, stopped.buffer, stopped))
        assertTrue(stopped.out.size() < 20 * 5000)
        val refused = Recorder { false }
        assertFalse(Native.speak(engine, long, false, "", 100, refused.buffer, refused))
        assertEquals(5000, refused.out.size())
        assertTrue(speak("Раз.", "fresh=1").isNotEmpty())
    }

    @Test
    fun callbacksThatThrowOrCallBack() {
        val thrown = Recorder { throw IllegalStateException("from the callback") }
        assertEquals("from the callback", assertThrows(IllegalStateException::class.java) { Native.speak(engine, long, false, "", 100, thrown.buffer, thrown) }.message)
        var problem: String? = null
        val reentrant = Recorder {
            problem = assertThrows(IllegalArgumentException::class.java) { Native.addDictionary(engine, "a=b") }.message
            false
        }
        assertFalse(Native.speak(engine, long, false, "", 100, reentrant.buffer, reentrant))
        assertEquals("the engine is speaking", problem)
        val closing = Recorder { Native.close(engine); true }
        assertFalse(Native.speak(engine, long, false, "", 100, closing.buffer, closing))
        assertEquals("the engine is closed", attempt(engine, "раз"))
    }

    @Test
    fun dictionaries() {
        assertEquals(2, Native.checkDictionary("кот=кошка\nre:(\\d+) руб=$1 рублей"))
        val expected = speak("Привет.", "fresh=1")
        assertEquals(1, Native.addDictionary(engine, "пока=привет"))
        assertTrue(speak("Пока.", "fresh=1").contentEquals(expected))
        Native.clearDictionaries(engine)
        assertNotEquals(expected.size, 0)
        assertTrue(!speak("Пока.", "fresh=1").contentEquals(expected))
    }
}
