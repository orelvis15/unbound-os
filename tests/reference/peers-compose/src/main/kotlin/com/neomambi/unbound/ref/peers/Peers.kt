package com.neomambi.unbound.ref.peers

/**
 * Datos sintéticos de APP-3, idénticos a rust/apps/peers/src/data.rs: 10 000
 * pares con nombre, vista previa, hora y mensajes sin leer deterministas.
 * Nada sale del dispositivo; son solo para medir la lista.
 */
object PeerData {
    const val INITIAL = 10_000

    private val FIRST = arrayOf(
        "Ana", "Bruno", "Carmen", "Darío", "Elena", "Fidel", "Gloria", "Héctor", "Irene", "Jorge",
        "Karla", "Luis", "Marta", "Néstor", "Olga", "Pablo", "Raquel", "Sergio", "Tania", "Ulises",
        "Vilma", "Yoel", "Zoe",
    )
    private val LAST = arrayOf(
        "Acosta", "Báez", "Castro", "Díaz", "Espinosa", "Fuentes", "García", "Hernández", "Iglesias",
        "Jiménez", "López", "Martínez", "Núñez", "Ortiz", "Pérez", "Quintana", "Rodríguez", "Suárez",
        "Torres", "Valdés", "Zayas",
    )
    private val PREVIEW = arrayOf(
        "¿Nos vemos mañana?", "Ya llegué", "Te mando la foto luego", "Sin cobertura, escribo después",
        "Recibido", "¿Tienes señal ahí?", "Gracias", "Voy en camino", "Avísame cuando puedas",
        "Perfecto", "Mañana sin falta", "¿Qué tal todo?", "Listo", "Un abrazo",
        "Nos vemos en el parque", "¿Sabes algo de Luis?", "Todo bien por aquí",
    )

    fun name(id: Int): String =
        if (id >= INITIAL) "Par nuevo ${id - INITIAL + 1}"
        else "${FIRST[id % FIRST.size]} ${LAST[(id / FIRST.size) % LAST.size]}"

    /** Iniciales: primera letra de las dos primeras palabras. */
    fun initials(id: Int): String {
        val words = name(id).split(' ')
        return words.take(2).joinToString("") { it.first().uppercase() }
    }

    fun preview(id: Int): String = PREVIEW[(id * 7) % PREVIEW.size]

    fun time(id: Int): String {
        val m = (id * 37) % 1440
        // Locale.ROOT: cifras latinas también con el sistema en árabe, como en Rust.
        return String.format(java.util.Locale.ROOT, "%02d:%02d", m / 60, m % 60)
    }

    fun baseUnread(id: Int): Int = if (id < INITIAL && id % 5 == 0) id % 9 + 1 else 0

    /** Par que recibe el mensaje número [n] (solo entre los iniciales). */
    fun arrival(n: Int): Int = ((n.toLong() * 7919 + 5003) % INITIAL).toInt()
}

/**
 * Estado de la lista como registro de operaciones, que se guarda entero:
 * [ARRIVAL] (llega un mensaje: el par sube arriba con uno más sin leer),
 * [NEW] (par nuevo arriba) o un id ≥ 0 (leído). Repetir el registro da el
 * mismo orden, así que basta para la rotación y la muerte del proceso.
 */
class PeerList(val log: IntArray = IntArray(0)) {
    val order: List<Int>
    private val unread: Map<Int, Int>

    init {
        val o = ArrayList<Int>(PeerData.INITIAL + 16)
        for (i in 0 until PeerData.INITIAL) o.add(i)
        val u = HashMap<Int, Int>()
        var arrivals = 0
        var added = 0
        for (op in log) {
            when {
                op == ARRIVAL -> {
                    val id = PeerData.arrival(arrivals++)
                    o.remove(id)
                    o.add(0, id)
                    u[id] = (u[id] ?: PeerData.baseUnread(id)) + 1
                }
                op == NEW -> o.add(0, PeerData.INITIAL + added++)
                op >= 0 -> u[op] = 0
            }
        }
        order = o
        unread = u
    }

    fun unread(id: Int): Int = unread[id] ?: PeerData.baseUnread(id)

    fun with(op: Int): PeerList = PeerList(log + op)

    companion object {
        const val ARRIVAL = -1
        const val NEW = -2
    }
}
