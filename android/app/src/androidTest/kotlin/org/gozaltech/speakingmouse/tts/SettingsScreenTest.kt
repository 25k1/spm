package org.gozaltech.speakingmouse.tts

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

@RunWith(AndroidJUnit4::class)
class SettingsScreenTest {
    @get:Rule
    val compose = createEmptyComposeRule()

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val preferences = EnginePreferences(context)
    private val folder = File(context.filesDir, Dictionaries.FOLDER)
    private val preview = PreviewText(context)

    @Before
    fun reset() {
        preferences.clear()
        preview.clear()
        folder.deleteRecursively()
    }

    @After
    fun clean() {
        reset()
    }

    private fun screen(test: () -> Unit) {
        ActivityScenario.launch(SettingsActivity::class.java).use { test() }
    }

    private fun setting(name: String) = Catalog.settings.first { it.name == name }

    @Test
    fun voiceIsChosenFromAllVoices() {
        screen {
            compose.onNodeWithTag("voice").assertTextEquals(context.getString(R.string.voice), "Петрович (petrovich)")
            compose.onNodeWithTag("voice").performClick()
            for (voice in Catalog.voices) {
                compose.onNodeWithTag("voice:${voice.id}").assertExists()
            }
            val last = Catalog.voices.last()
            compose.onNodeWithTag("voice:${last.id}").performScrollTo().assertIsDisplayed().performClick()
            compose.onNodeWithTag("voice").assertTextEquals(context.getString(R.string.voice), "${last.name} (${last.id})")
            assertEquals(last.index, preferences.voice)
        }
    }

    @Test
    fun switchesAndSlidersStoreSettings() {
        screen {
            val stress = compose.onNodeWithTag("setting:stress").performScrollTo()
            stress.assertIsOn()
            stress.performClick()
            stress.assertIsOff()
            assertEquals(0, preferences["stress"])

            val own = context.getString(R.string.voice_own)
            compose.onNodeWithTag("value:rate").performScrollTo().assertTextEquals(own)
            compose.onNodeWithTag("setting:rate").assertIsNotEnabled()
            compose.onNodeWithTag("own:rate").performClick()
            assertEquals(50, preferences["rate"])
            compose.onNodeWithTag("increase:rate").performClick()
            compose.onNodeWithTag("value:rate").assertTextEquals("51")
            compose.onNodeWithTag("setting:rate").assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "51"))
            assertEquals(51, preferences["rate"])
            compose.onNodeWithTag("own:rate").performClick()
            assertNull(preferences["rate"])

            compose.onNodeWithTag("decrease:volume").performScrollTo().performClick()
            assertEquals(setting("volume").default!! - 1, preferences["volume"])

            compose.onNodeWithText(context.getString(R.string.restore_defaults)).performScrollTo().performClick()
            compose.onNodeWithText(context.getString(R.string.defaults_restored)).assertIsDisplayed()
            assertNull(preferences["stress"])
            assertNull(preferences["volume"])
            compose.onNodeWithTag("setting:stress").performScrollTo().assertIsOn()
        }
    }

    @Test
    fun thePreviewTextIsKept() {
        val sample = context.getString(R.string.sample_text)
        screen {
            compose.onNodeWithTag("preview").assertTextContains(sample)
            compose.onNodeWithTag("preview").performTextReplacement("Проверка связи.")
            compose.waitForIdle()
            assertEquals("Проверка связи.", preview.text)
            compose.onNodeWithText(context.getString(R.string.restore_defaults)).performScrollTo().performClick()
            assertEquals("Проверка связи.", preview.text)
        }
        screen {
            compose.onNodeWithTag("preview").assertTextContains("Проверка связи.")
            compose.onNodeWithTag("preview").performTextReplacement("")
            compose.waitForIdle()
            assertEquals("", preview.text)
        }
    }

    @Test
    fun dictionariesAreListedAndRemoved() {
        Dictionaries(folder).save("names.dic", "пока=привет\nкот=кошка")
        screen {
            val entries = context.resources.getQuantityString(R.plurals.entries, 2, 2)
            compose.onNodeWithText("names.dic: $entries").performScrollTo().assertIsDisplayed()
            compose.onNodeWithText(context.getString(R.string.remove)).performClick()
            compose.onNodeWithText(context.getString(R.string.no_dictionaries)).performScrollTo().assertIsDisplayed()
            compose.onNodeWithText(context.getString(R.string.removed, "names.dic")).assertIsDisplayed()
            assertFalse(File(folder, "names.dic").exists())
        }
    }
}
