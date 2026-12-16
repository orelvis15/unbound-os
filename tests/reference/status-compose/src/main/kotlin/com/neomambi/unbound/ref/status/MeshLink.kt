package com.neomambi.unbound.ref.status

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import com.neomambi.unbound.common.IUnboundMesh
import com.neomambi.unbound.common.Unbound
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors

/**
 * Contadores de la malla, como los lee MeshSection de la app Java, y su
 * salida por la malla (null si el servicio no la tiene).
 */
data class MeshCounts(
    val contacts: Int,
    val own: Int,
    val relay: Int,
    val bytes: Long,
    val relaying: Boolean,
    val share: EgressShare? = null,
)

/**
 * Vinculado a UnboundMesh mientras la pantalla está iniciada y leído cada
 * 3 s fuera del hilo principal. `onCounts(null)` sin servicio.
 */
class MeshLink(private val context: Context, private val onCounts: (MeshCounts?) -> Unit) {
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var mesh: IUnboundMesh? = null
    @Volatile private var closed = false
    private var bound = false

    private val conn =
        object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                mesh = IUnboundMesh.Stub.asInterface(binder)
                refresh()
            }

            override fun onServiceDisconnected(name: ComponentName?) {
                mesh = null
                refresh()
            }
        }

    private val poll =
        object : Runnable {
            override fun run() {
                refresh()
                main.postDelayed(this, 3_000)
            }
        }

    fun open() {
        bound =
            runCatching {
                context.bindService(
                    Intent(Unbound.ACTION_BIND_MESH).setPackage(Unbound.PKG_MESH),
                    conn,
                    Context.BIND_AUTO_CREATE,
                )
            }.getOrDefault(false)
        main.post(poll)
    }

    fun close() {
        closed = true
        main.removeCallbacks(poll)
        if (bound) runCatching { context.unbindService(conn) }
        mesh = null
        io.shutdown()
    }

    private fun refresh() {
        if (closed) return
        io.execute {
            val c = read(mesh)
            main.post { if (!closed) onCounts(c) }
        }
    }

    private fun read(m: IUnboundMesh?): MeshCounts? =
        runCatching {
            if (m == null || m.apiVersion < 1) return@runCatching null
            val q = JSONObject(m.queueStatsJson)
            MeshCounts(
                JSONArray(m.listContactsJson()).length(),
                q.optInt("ownItems"),
                q.optInt("relayItems"),
                q.optLong("totalBytes"),
                q.optBoolean("relaying"),
                egressOf(m),
            )
        }.getOrNull()
}
