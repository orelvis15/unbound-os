package com.neomambi.unbound.ref.launcher

import android.util.AtomicFile
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Favoritas en files/launcher.bin con el formato de rust/apps/launcher
 * (favorites.rs): `1 n:u32 (paquete:cadena clase:cadena serie:u64)*`.
 */
object Favorites {
    const val FILE_NAME = "launcher.bin"

    fun read(dir: File): List<String> = synchronized(this) {
        val bytes = try {
            AtomicFile(File(dir, FILE_NAME)).readFully()
        } catch (e: java.io.IOException) {
            return emptyList()
        }
        decode(bytes) ?: emptyList()
    }

    fun write(dir: File, keys: List<String>): Boolean = synchronized(this) {
        val f = AtomicFile(File(dir, FILE_NAME))
        val out = try {
            f.startWrite()
        } catch (e: java.io.IOException) {
            return false
        }
        return try {
            out.write(encode(keys))
            f.finishWrite(out)
            true
        } catch (e: java.io.IOException) {
            f.failWrite(out)
            false
        }
    }

    private fun encode(keys: List<String>): ByteArray {
        val o = ByteArrayOutputStream()
        o.write(1)
        u32(o, keys.size)
        for (k in keys) {
            val slash = k.indexOf('/')
            val hash = k.lastIndexOf('#')
            for (s in listOf(k.substring(0, slash), k.substring(slash + 1, hash))) {
                val b = s.toByteArray(Charsets.UTF_8)
                u32(o, b.size)
                o.write(b)
            }
            val serial = k.substring(hash + 1).toLong()
            for (i in 0 until 8) o.write(((serial ushr (8 * i)) and 0xff).toInt())
        }
        return o.toByteArray()
    }

    private fun decode(b: ByteArray): List<String>? = try {
        val buf = ByteBuffer.wrap(b).order(ByteOrder.LITTLE_ENDIAN)
        if (buf.get().toInt() != 1) null else {
            val n = buf.int
            val out = ArrayList<String>()
            repeat(n) {
                val pkg = str(buf)
                val cls = str(buf)
                val serial = buf.long
                val k = "$pkg/$cls#$serial"
                if (k !in out) out.add(k)
            }
            if (buf.hasRemaining()) null else out
        }
    } catch (e: RuntimeException) {
        null
    }

    private fun str(b: ByteBuffer): String {
        val n = b.int
        require(n >= 0 && n <= b.remaining())
        val a = ByteArray(n)
        b.get(a)
        return String(a, Charsets.UTF_8)
    }

    private fun u32(o: ByteArrayOutputStream, v: Int) {
        for (i in 0 until 4) o.write((v ushr (8 * i)) and 0xff)
    }
}
