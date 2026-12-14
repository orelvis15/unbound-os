package com.neomambi.unbound.ref.status

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.RemoteException
import com.neomambi.unbound.common.IUnboundTunnel
import com.neomambi.unbound.common.IUnboundTunnelListener
import com.neomambi.unbound.common.TunnelStatus
import com.neomambi.unbound.common.Unbound
import java.util.concurrent.Executors

/** Lo que sabe la pantalla del túnel (mismas reglas que rust/apps/settings). */
sealed interface Link {
    data object Waiting : Link

    data class Verified(val epoch: Int, val status: TunnelStatus) : Link

    data object Unverified : Link
}

/**
 * Vinculación con épocas: cada conexión tiene una época nueva, una pérdida
 * pasa a [Link.Unverified] y un evento de una época perdida o anterior se
 * descarta. Las lecturas van por un único hilo y se entregan en el principal.
 */
class TunnelLink(private val context: Context, private val onLink: (Link) -> Unit) : ServiceConnection {
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor()
    private var epoch = 0
    private var floor = 0
    private var current: Link = Link.Waiting
    private var closed = false

    fun open() {
        val intent = Intent(Unbound.ACTION_BIND_TUNNEL).setPackage(Unbound.PKG_TUNNEL)
        val ok = runCatching { context.bindService(intent, this, Context.BIND_AUTO_CREATE) }.getOrDefault(false)
        if (!ok) lost(epoch)
    }

    fun close() {
        closed = true
        io.shutdownNow()
        runCatching { context.unbindService(this) }
    }

    override fun onServiceConnected(name: ComponentName, binder: IBinder) {
        if (closed) return
        val e = ++epoch
        val service = IUnboundTunnel.Stub.asInterface(binder)
        io.execute {
            try {
                binder.linkToDeath({ main.post { lost(e) } }, 0)
                service.registerListener(object : IUnboundTunnelListener.Stub() {
                    override fun onStatus(ignored: TunnelStatus) {
                        runCatching { io.execute { read(e, service) } }
                    }
                })
                read(e, service)
            } catch (ex: RemoteException) {
                main.post { lost(e) }
            }
        }
    }

    override fun onServiceDisconnected(name: ComponentName) = lost(epoch)

    override fun onBindingDied(name: ComponentName) {
        lost(epoch)
        if (closed) return
        runCatching { context.unbindService(this) }
        open()
    }

    override fun onNullBinding(name: ComponentName) = lost(epoch)

    private fun read(e: Int, service: IUnboundTunnel) {
        val st = try {
            service.status
        } catch (ex: RemoteException) {
            null
        }
        main.post { if (st == null) lost(e) else snapshot(e, st) }
    }

    private fun snapshot(e: Int, st: TunnelStatus) {
        if (closed || e < floor) return
        val c = current
        if (c is Link.Verified && e < c.epoch) return
        floor = e
        publish(Link.Verified(e, st))
    }

    private fun lost(e: Int) {
        if (closed) return
        floor = maxOf(floor, e + 1)
        publish(Link.Unverified)
    }

    private fun publish(link: Link) {
        current = link
        onLink(link)
    }
}
