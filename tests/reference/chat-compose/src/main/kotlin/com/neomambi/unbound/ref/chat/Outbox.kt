package com.neomambi.unbound.ref.chat

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets

/**
 * La bandeja de salida de rust/apps/chat/src/outbox.rs, inmutable: mismo
 * transporte simulado (recibos a tiempos fijos, con duplicados y fuera de
 * orden según el id), los estados solo avanzan y el mismo formato de archivo
 * («UCH1», little endian).
 */
enum class State(val label: String) {
    Sending("Enviando"),
    Sent("Enviado"),
    Delivered("Entregado"),
    Read("Leído"),
}

data class Message(val id: Int, val text: String, val sentMs: Long, val state: State, val nextReceipt: Int)

data class Due(val atMs: Long, val id: Int, val index: Int)

private val PLAIN = listOf(400L to State.Sent, 900L to State.Delivered, 1500L to State.Read)
private val DUPLICATE = listOf(400L to State.Sent, 900L to State.Delivered, 1000L to State.Delivered, 1500L to State.Read)
private val OUT_OF_ORDER = listOf(400L to State.Sent, 900L to State.Read, 1200L to State.Delivered)

fun receipts(id: Int): List<Pair<Long, State>> = when (id % 3) {
    1 -> DUPLICATE
    2 -> OUT_OF_ORDER
    else -> PLAIN
}

data class Outbox(val nextId: Int = 0, val messages: List<Message> = emptyList()) {

    fun send(text: String, nowMs: Long): Outbox =
        Outbox(nextId + 1, messages + Message(nextId, text, nowMs, State.Sending, 0))

    /** El recibo [index] de [id], solo si es el siguiente que falta; el estado no retrocede. */
    fun receipt(id: Int, index: Int): Outbox? {
        val i = messages.indexOfFirst { it.id == id }
        if (i < 0) return null
        val m = messages[i]
        val list = receipts(id)
        if (index != m.nextReceipt || index >= list.size) return null
        val state = maxOf(m.state, list[index].second)
        return copy(messages = messages.toMutableList().also { it[i] = m.copy(state = state, nextReceipt = index + 1) })
    }

    fun nextDue(): Due? = messages
        .mapNotNull { m -> receipts(m.id).getOrNull(m.nextReceipt)?.let { Due(m.sentMs + it.first, m.id, m.nextReceipt) } }
        .minWithOrNull(compareBy<Due> { it.atMs }.thenBy { it.id })

    fun encode(): ByteArray {
        val texts = messages.map { it.text.toByteArray(StandardCharsets.UTF_8) }
        val b = ByteBuffer.allocate(12 + texts.sumOf { 18 + it.size }).order(ByteOrder.LITTLE_ENDIAN)
        b.put(MAGIC).putInt(nextId).putInt(messages.size)
        messages.forEachIndexed { i, m ->
            b.putInt(m.id).putLong(m.sentMs).put(m.state.ordinal.toByte()).put(m.nextReceipt.toByte())
            b.putInt(texts[i].size).put(texts[i])
        }
        return b.array()
    }

    companion object {
        private val MAGIC = "UCH1".toByteArray(StandardCharsets.US_ASCII)

        fun decode(bytes: ByteArray): Outbox? = try {
            val b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            val magic = ByteArray(4).also { b.get(it) }
            if (!magic.contentEquals(MAGIC)) return null
            val nextId = b.int
            val n = b.int
            if (n < 0) return null
            val out = ArrayList<Message>()
            repeat(n) {
                val id = b.int
                val sent = b.long
                val state = State.entries.getOrNull(b.get().toInt()) ?: return null
                val next = b.get().toInt() and 0xff
                val len = b.int
                if (len < 0 || len > b.remaining()) return null
                val text = ByteArray(len).also { b.get(it) }
                val decoded = StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(text)).toString()
                if (id !in 0 until nextId || next > receipts(id).size || out.any { it.id == id }) return null
                out += Message(id, decoded, sent, state, next)
            }
            if (b.hasRemaining()) null else Outbox(nextId, out)
        } catch (e: java.nio.BufferUnderflowException) {
            null
        } catch (e: CharacterCodingException) {
            null
        }
    }
}
