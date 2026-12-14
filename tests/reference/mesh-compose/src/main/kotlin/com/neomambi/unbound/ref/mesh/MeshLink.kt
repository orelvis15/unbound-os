package com.neomambi.unbound.ref.mesh

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import com.neomambi.unbound.common.IUnboundMesh
import com.neomambi.unbound.common.IUnboundMeshListener
import com.neomambi.unbound.common.Unbound
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** Datos de la pantalla principal, leídos del servicio de malla. */
data class Snapshot(
    val url: String,
    val fingerprint: String,
    val contactsJson: String,
    val queueJson: String,
    val statusJson: String,
)

/**
 * Lectura continua del servicio de malla (las mismas reglas que MeshBridge de
 * apps/mesh): al conectar, con cada aviso del servicio, tras cada orden y cada
 * [period] ms; solo entrega lo que cambió, en el hilo principal. `null` es
 * «servicio no disponible».
 */
class MeshLink<T : Any>(
    private val context: Context,
    private val period: Long,
    private val read: (IUnboundMesh) -> T,
    private val onValue: (T?) -> Unit,
) : ServiceConnection {
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadScheduledExecutor()
    @Volatile private var service: IUnboundMesh? = null
    @Volatile private var closed = false
    private var last: T? = null
    private var lost = false

    private val events = object : IUnboundMeshListener.Stub() {
        override fun onMessage(contactId: String, messageId: String, body: ByteArray, sentAt: Long) = refresh()
        override fun onMessageState(messageId: String, state: Int) = refresh()
        override fun onIdentityChanged(contactId: String) = refresh()
        override fun onPublicMessage(peerId: String, nickname: String, text: String) {}
    }

    fun open() {
        val ok = runCatching { context.bindService(intent(), this, Context.BIND_AUTO_CREATE) }.getOrDefault(false)
        if (!ok) {
            main.post { onValue(null) }
            return
        }
        OPEN.add(this)
        worker.scheduleWithFixedDelay(::poll, period, period, TimeUnit.MILLISECONDS)
    }

    fun close() {
        closed = true
        OPEN.remove(this)
        val s = service
        service = null
        runCatching { worker.execute { runCatching { s?.unregisterListener(events) } } }
        worker.shutdown()
        runCatching { context.unbindService(this) }
    }

    fun refresh() {
        if (!closed) runCatching { worker.execute(::poll) }
    }

    private fun poll() {
        val s = service ?: return
        if (closed) return
        val now = runCatching { read(s) }.getOrNull()
        if (now == null) {
            if (!lost) {
                lost = true
                last = null
                main.post { if (!closed) onValue(null) }
            }
            return
        }
        lost = false
        if (now != last) {
            last = now
            main.post { if (!closed) onValue(now) }
        }
    }

    override fun onServiceConnected(name: ComponentName, binder: IBinder) {
        val s = IUnboundMesh.Stub.asInterface(binder)
        worker.execute {
            if (closed) return@execute
            val ok = runCatching { s.apiVersion >= 2 && run { s.registerListener(events); true } }.getOrDefault(false)
            if (!ok) {
                main.post { if (!closed) onValue(null) }
                return@execute
            }
            service = s
            poll()
        }
    }

    override fun onServiceDisconnected(name: ComponentName) {
        service = null
        worker.execute {
            last = null
            lost = true
            main.post { if (!closed) onValue(null) }
        }
    }

    override fun onBindingDied(name: ComponentName) = onServiceDisconnected(name)

    override fun onNullBinding(name: ComponentName) = onServiceDisconnected(name)

    companion object {
        private val OPEN = java.util.concurrent.CopyOnWriteArraySet<MeshLink<*>>()

        fun intent(): Intent = Intent(Unbound.ACTION_BIND_MESH).setPackage(Unbound.PKG_MESH)

        /** Tras cada orden: las lecturas abiertas se repiten. */
        fun kick() = OPEN.forEach { it.refresh() }
    }
}

/**
 * Órdenes sueltas al servicio, cada una con su propia vinculación: el
 * resultado llega en el hilo principal; `null` si no se pudo atender.
 */
object MeshCalls {
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private const val BIND_TIMEOUT_MS = 10_000L

    sealed interface Outcome<out T> {
        data class Ok<T>(val value: T) : Outcome<T>

        data class Failed(val error: Throwable) : Outcome<Nothing>

        data object Unavailable : Outcome<Nothing>
    }

    fun <T> call(context: Context, block: (IUnboundMesh) -> T, onResult: (Outcome<T>) -> Unit) {
        val app = context.applicationContext
        val conn = object : ServiceConnection {
            var done = false

            fun finish() {
                done = true
                runCatching { app.unbindService(this) }
            }

            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                if (done) return
                done = true
                val s = IUnboundMesh.Stub.asInterface(binder)
                io.execute {
                    val r: Outcome<T> = try {
                        Outcome.Ok(block(s))
                    } catch (e: IllegalStateException) {
                        Outcome.Failed(e)
                    } catch (e: IllegalArgumentException) {
                        Outcome.Failed(e)
                    } catch (e: Exception) {
                        Outcome.Unavailable
                    }
                    MeshLink.kick()
                    main.post {
                        onResult(r)
                        finish()
                    }
                }
            }

            override fun onServiceDisconnected(name: ComponentName?) {
                if (!done) {
                    onResult(Outcome.Unavailable)
                    finish()
                }
            }

            override fun onBindingDied(name: ComponentName) = onServiceDisconnected(name)

            override fun onNullBinding(name: ComponentName) = onServiceDisconnected(name)
        }
        val bound = runCatching { app.bindService(MeshLink.intent(), conn, Context.BIND_AUTO_CREATE) }.getOrDefault(false)
        if (!bound) {
            runCatching { app.unbindService(conn) }
            onResult(Outcome.Unavailable)
            return
        }
        main.postDelayed({ conn.onServiceDisconnected(null) }, BIND_TIMEOUT_MS)
    }
}
