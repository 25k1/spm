package org.gozaltech.speakingmouse.tts

import java.io.File

class Dictionaries(private val folder: File) {
    fun list(): List<File> = folder.listFiles { file -> file.isFile }?.sortedBy { it.name.lowercase() } ?: emptyList()

    fun signature(): String = list().joinToString("\n") { "${it.name}\t${it.length()}\t${it.lastModified()}" }

    fun save(name: String, text: String): File {
        folder.mkdirs()
        val file = File(folder, safeName(name))
        file.writeText(text)
        return file
    }

    fun remove(file: File) {
        file.delete()
    }

    companion object {
        const val FOLDER = "dictionaries"

        fun safeName(name: String): String {
            val base = name.substringAfterLast('/').replace(Regex("[^\\p{L}\\p{N}._ -]"), "_").trim().trimStart('.')
            return base.ifEmpty { "dictionary.dic" }
        }
    }
}
