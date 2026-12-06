package org.gozaltech.speakingmouse.tts

import android.speech.tts.TextToSpeech
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class SpeechTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun settingsText() {
        assertEquals("voice=2\n", Speech.settingsText(emptyMap(), 2, 100))
        assertEquals("voice=4\npauses=50\nrate=70\ntune=100\n", Speech.settingsText(mapOf("rate" to 70, "pauses" to 50, "voice" to 1, "tune" to 3), 4, 250))
        assertEquals(25, Speech.tune(50))
        assertEquals(0, Speech.tune(0))
        assertEquals(51, Speech.tune(101))
    }

    @Test
    fun ssmlAndLanguages() {
        assertTrue(Speech.isSsml("  <speak>раз</speak>"))
        assertTrue(Speech.isSsml("<SPEAK version=\"1.0\">"))
        assertFalse(Speech.isSsml("a <speak>"))
        assertEquals(TextToSpeech.LANG_COUNTRY_AVAILABLE, Speech.availability("rus", "RUS"))
        assertEquals(TextToSpeech.LANG_COUNTRY_AVAILABLE, Speech.availability("ru", "ru"))
        assertEquals(TextToSpeech.LANG_AVAILABLE, Speech.availability("rus", ""))
        assertEquals(TextToSpeech.LANG_AVAILABLE, Speech.availability("rus", "UKR"))
        assertEquals(TextToSpeech.LANG_NOT_SUPPORTED, Speech.availability("eng", "USA"))
        assertEquals(TextToSpeech.LANG_NOT_SUPPORTED, Speech.availability(null, null))
    }

    @Test
    fun dictionaryFiles() {
        assertEquals("my.dic", Dictionaries.safeName("my.dic"))
        assertEquals("словарь 1.dic", Dictionaries.safeName("словарь 1.dic"))
        assertEquals("evil.dic", Dictionaries.safeName("../../evil.dic"))
        assertEquals("a_b.dic", Dictionaries.safeName("a:b.dic"))
        assertEquals("dictionary.dic", Dictionaries.safeName("..."))
        val dictionaries = Dictionaries(folder.newFolder("dictionaries"))
        assertEquals(emptyList<String>(), dictionaries.list().map { it.name })
        dictionaries.save("b.dic", "б=в")
        val a = dictionaries.save("A.dic", "а=б")
        val before = dictionaries.signature()
        assertEquals(listOf("A.dic", "b.dic"), dictionaries.list().map { it.name })
        dictionaries.remove(a)
        assertEquals(listOf("b.dic"), dictionaries.list().map { it.name })
        assertTrue(before != dictionaries.signature())
    }
}
