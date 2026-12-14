package com.neomambi.unbound.ref.mesh

import org.json.JSONArray
import org.json.JSONObject

/** Textos de la app Java (apps/mesh/src/main/res/values/strings.xml). */
object T {
    const val WARNING = "Los mensajes locales viajan por Bluetooth entre teléfonos cercanos. Están cifrados de " +
        "extremo a extremo, pero quien esté cerca puede notar que hay un teléfono usando la malla. Si otra persona " +
        "reenvía tu mensaje, ve que existe un mensaje y su tamaño, no su contenido. «Aceptado por un vecino» no " +
        "significa entregado."
    const val MY_CARD = "Mi tarjeta de contacto"
    const val SHOW_QR = "Mostrar QR"
    const val COPY_CARD = "Copiar tarjeta"
    const val ADD_CONTACT = "Añadir contacto"
    const val ADD_FROM_IMAGE = "Leer QR de una imagen"
    const val ADD_FROM_TEXT = "Pegar tarjeta"
    const val CONTACTS = "Contactos verificados"
    const val NO_CONTACTS = "Aún no hay contactos. Escanea en persona la tarjeta de la otra persona y compara la huella."
    const val PRESENT = "cerca"
    const val ABSENT = "no visible"
    const val IDENTITY_CHANGED = "IDENTIDAD CAMBIADA: verificar de nuevo"
    const val RELAY_TITLE = "Ayudar a reenviar mensajes de otros"
    const val DISCOVERY = "Hacerme visible 10 minutos"
    const val PURGE_QUEUE = "Borrar cola"
    const val PURGE_CONFIRM = "¿Borrar todos los mensajes pendientes, propios y de otros? No se puede deshacer."
    const val REVOKE = "Revocar contacto"
    const val CONFIRM_IDENTITY = "Aceptar claves nuevas"
    const val YES = "Sí"
    const val CANCEL = "Cancelar"
    const val OK = "Aceptar"
    const val ADDED = "Contacto añadido"
    const val ADD_KNOWN = "Ya era un contacto"
    const val ADD_INVALID = "La tarjeta no es válida"
    const val ADD_KEY_CHANGED = "Ese contacto tiene ahora otras claves: compara la huella antes de aceptar"
    const val ADD_SELF = "Es tu propia tarjeta"
    const val ADD_SAME_NAME = "Ya hay un contacto con ese nombre. ¿Es otra persona?"
    const val ADD_AS_NEW = "Es otra persona"
    const val PASTE_HINT = "neomambi://contact?…"
    const val NO_QR = "No se encontró un QR en la imagen"
    const val PERMISSIONS_NEEDED = "Sin permiso de dispositivos cercanos la malla no puede usar Bluetooth."
    const val SERVICE_UNAVAILABLE = "Servicio de malla no disponible."
    const val MESSAGE_HINT = "Mensaje"
    const val SEND = "Enviar"
    const val TTL_LABEL = "Caduca en"
    val TTL_NAMES = listOf("1 hora", "6 horas", "24 horas")
    val TTL_MILLIS = longArrayOf(3_600_000L, 6 * 3_600_000L, 86_400_000L)
    const val TOO_LONG = "El mensaje es demasiado largo"
    const val CARD_PREFIX = "neomambi://contact"

    fun fingerprint(grouped: String) = "Huella: $grouped"

    fun contactLine(nick: String, state: String) = "$nick · $state"

    fun relayText(quota: String) = "Guarda hasta $quota de mensajes cifrados de otras personas durante 24 h y los " +
        "entrega cuando se encuentra con su destino. No puedes leerlos. Se desactiva con batería baja."

    fun discoveryActive(time: String) = "Visible hasta $time"

    fun queue(own: Long, relay: Long, size: String) = "Cola: $own propios, $relay de otros, $size"

    fun revokeConfirm(nick: String) =
        "¿Revocar a $nick? Se cancelan sus sesiones y los mensajes pendientes para esa persona."

    fun confirmIdentityText(nick: String, grouped: String) =
        "$nick presenta claves nuevas.\n\nHuella nueva:\n$grouped\n\nAcéptalas solo si la habéis comparado en persona."

    fun sendError(reason: String) = "No se pudo enviar: $reason"

    /** MeshActivity.group. */
    fun group(hex: String): String {
        val b = StringBuilder()
        var i = 0
        while (i < hex.length) {
            if (i > 0) b.append(if (i % 32 == 0) '\n' else ' ')
            b.append(hex, i, minOf(hex.length, i + 4))
            i += 4
        }
        return b.toString()
    }

    /** ConversationActivity.stateLabel. */
    fun stateLabel(state: Int) = when (state) {
        1 -> "En cola"
        2 -> "Aceptado por un vecino (no entregado)"
        3 -> "Entregado"
        4 -> "Caducado"
        5 -> "Cancelado"
        else -> "—"
    }
}

data class Contact(
    val id: String,
    val nickname: String,
    val changed: Boolean,
    val pendingFingerprint: String,
    val present: Boolean,
)

data class Queue(val own: Long, val relay: Long, val bytes: Long, val relaying: Boolean)

data class Status(val permissions: Boolean, val discoveryActive: Boolean, val discoveryUntil: Long)

data class Entry(val id: String, val out: Boolean, val text: String, val at: Long, val state: Int)

/** Lecturas tolerantes, como optString/optBoolean de la app Java. */
object Parse {
    fun contacts(json: String): List<Contact> = runCatching {
        val a = JSONArray(json)
        (0 until a.length()).mapNotNull { i ->
            val c = a.optJSONObject(i) ?: return@mapNotNull null
            Contact(
                c.optString("id"),
                c.optString("nickname"),
                c.optString("status") == "IDENTITY_CHANGED",
                c.optString("pendingFingerprint"),
                c.optBoolean("present"),
            )
        }
    }.getOrDefault(emptyList())

    fun queue(json: String): Queue = runCatching {
        val o = JSONObject(json)
        Queue(o.optLong("ownItems"), o.optLong("relayItems"), o.optLong("totalBytes"), o.optBoolean("relaying"))
    }.getOrDefault(Queue(0, 0, 0, false))

    fun status(json: String): Status = runCatching {
        val o = JSONObject(json)
        Status(o.optBoolean("permissions"), o.optBoolean("discoveryActive"), o.optLong("discoveryUntil"))
    }.getOrDefault(Status(false, false, 0))

    fun history(json: String): List<Entry> = runCatching {
        val a = JSONArray(json)
        (0 until a.length()).mapNotNull { i ->
            val e = a.optJSONObject(i) ?: return@mapNotNull null
            Entry(e.optString("id"), e.optBoolean("out"), e.optString("text"), e.optLong("at"), e.optInt("state"))
        }
    }.getOrDefault(emptyList())
}
