package com.neomambi.unbound.ref.appearance

import android.util.AtomicFile
import java.io.File
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/** Mismo formato que rust/apps/appearance/src/prefs.rs: `1 tema tamaño idioma`. */
data class Prefs(val theme: Int = THEME_SYSTEM, val size: Int = SIZE_NORMAL, val lang: Int = LANG_ES) {
    fun encode() = byteArrayOf(1, theme.toByte(), size.toByte(), lang.toByte())

    val textScale: Float
        get() = when (size) {
            SIZE_LARGE -> 1.15f
            SIZE_LARGER -> 1.3f
            else -> 1f
        }

    companion object {
        const val THEME_SYSTEM = 0
        const val THEME_LIGHT = 1
        const val THEME_DARK = 2
        const val SIZE_NORMAL = 0
        const val SIZE_LARGE = 1
        const val SIZE_LARGER = 2
        const val LANG_ES = 0
        const val LANG_EN = 1
        const val LANG_AR = 2

        fun decode(b: ByteArray?): Prefs? {
            if (b == null || b.size != 4 || b[0].toInt() != 1) return null
            val (t, s, l) = Triple(b[1].toInt(), b[2].toInt(), b[3].toInt())
            if (t !in 0..2 || s !in 0..2 || l !in 0..2) return null
            return Prefs(t, s, l)
        }

        fun langFromLocale(language: String) = when (language) {
            "en" -> LANG_EN
            "ar" -> LANG_AR
            else -> LANG_ES
        }
    }
}

/**
 * android.util.AtomicFile no sincroniza: una lectura durante una escritura
 * borra el `.new` a medias. Todo acceso pasa por un cerrojo de proceso y solo
 * la última escritura pedida llega al disco (igual que la app en Rust).
 */
class PrefsStore(dir: File) {
    private val file = AtomicFile(File(dir, "appearance.bin"))

    fun read(): Prefs? = lock.withLock {
        try {
            Prefs.decode(file.readFully())
        } catch (_: java.io.IOException) {
            null
        }
    }

    /** Devuelve `null` si otra escritura más reciente la sustituyó. */
    fun write(p: Prefs, version: Long): Boolean? = lock.withLock {
        if (latest.get() != version) return null
        var out: java.io.FileOutputStream? = null
        try {
            out = file.startWrite()
            out.write(p.encode())
            file.finishWrite(out)
            true
        } catch (_: java.io.IOException) {
            if (out != null) file.failWrite(out)
            false
        }
    }

    fun nextVersion() = latest.incrementAndGet()

    companion object {
        private val lock = ReentrantLock()
        private val latest = AtomicLong()
    }
}
