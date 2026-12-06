package org.gozaltech.speakingmouse.tts

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream

data class DictionaryRow(val file: File, val summary: String)

data class Notice(val message: String, val problem: Boolean = false)

class SettingsModel(private val context: Context) {
    private val preferences = EnginePreferences(context)
    private val dictionaries = Dictionaries(File(context.filesDir, Dictionaries.FOLDER))
    private val values = mutableStateMapOf<String, Int>()
    private val previewText = PreviewText(context)

    var voice by mutableIntStateOf(preferences.voice)
        private set
    val files = mutableStateListOf<DictionaryRow>()
    val preview = TextFieldState(previewText.text)
    var spoken by mutableStateOf<IntRange?>(null)

    init {
        reload()
    }

    private fun reload() {
        voice = preferences.voice
        values.clear()
        for (setting in Catalog.adjustable) {
            preferences[setting.name]?.let { values[setting.name] = it }
        }
        files.clear()
        files += dictionaries.list().map { file ->
            val summary = try {
                entries(Native.checkDictionary(file.readText()))
            } catch (e: IllegalArgumentException) {
                e.message ?: ""
            }
            DictionaryRow(file, summary)
        }
    }

    fun chooseVoice(index: Int) {
        preferences.voice = index
        voice = preferences.voice
    }

    fun keepPreview(text: String) {
        if (text != previewText.text) {
            previewText.text = text
            spoken = null
        }
    }

    fun previewText(): String = preview.text.toString()

    fun textToSpeak(): String = previewText().ifBlank { context.getString(R.string.sample_text) }

    operator fun get(setting: SettingEntry): Int? = values[setting.name]

    operator fun set(setting: SettingEntry, value: Int?) {
        preferences[setting.name] = value
        if (value == null) values.remove(setting.name) else values[setting.name] = value
    }

    fun restoreDefaults(): Notice {
        preferences.clear()
        reload()
        return Notice(context.getString(R.string.defaults_restored))
    }

    fun remove(row: DictionaryRow): Notice {
        dictionaries.remove(row.file)
        reload()
        return Notice(context.getString(R.string.removed, row.file.name))
    }

    fun import(uri: Uri): Notice {
        val name = displayName(uri) ?: uri.lastPathSegment ?: "dictionary.dic"
        val text = try {
            context.contentResolver.openInputStream(uri)?.use { stream ->
                val bytes = stream.buffered().readBytesUpTo(LARGEST_DICTIONARY + 1)
                if (bytes.size > LARGEST_DICTIONARY) null else bytes.toString(Charsets.UTF_8)
            }
        } catch (e: IOException) {
            null
        } ?: return Notice(context.getString(R.string.cannot_read, name), problem = true)
        return try {
            val count = Native.checkDictionary(text)
            val saved = dictionaries.save(name, text)
            reload()
            Notice(context.getString(R.string.imported, saved.name, entries(count)))
        } catch (e: IllegalArgumentException) {
            Notice(context.getString(R.string.invalid_dictionary, name, e.message ?: ""), problem = true)
        }
    }

    private fun entries(count: Int): String = context.resources.getQuantityString(R.plurals.entries, count, count)

    private fun displayName(uri: Uri): String? =
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }

    private fun InputStream.readBytesUpTo(limit: Int): ByteArray {
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(BUFFER)
        while (out.size() < limit) {
            val count = read(buffer, 0, minOf(buffer.size, limit - out.size()))
            if (count < 0) break
            out.write(buffer, 0, count)
        }
        return out.toByteArray()
    }

    private companion object {
        const val BUFFER = 8192
        const val LARGEST_DICTIONARY = 4 * 1024 * 1024
    }
}
