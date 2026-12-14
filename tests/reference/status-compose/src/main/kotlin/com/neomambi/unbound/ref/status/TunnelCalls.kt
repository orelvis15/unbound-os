package com.neomambi.unbound.ref.status

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import com.neomambi.unbound.common.IUnboundTunnel
import com.neomambi.unbound.common.Unbound
import java.util.concurrent.Executors

/**
 * Llamadas sueltas al túnel, cada una con su propia vinculación (las mismas
 * reglas que TunnelActions de apps/ui-settings): se hace una sola vez y el
 * resultado llega en el hilo principal; `null` si no se pudo atender.
 */
object TunnelCalls {
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private const val BIND_TIMEOUT_MS = 10_000L

    fun <T : Any> call(context: Context, block: (IUnboundTunnel) -> T?, onResult: (T?) -> Unit) {
        val app = context.applicationContext
        val conn =
            object : ServiceConnection {
                var done = false

                fun finish() {
                    done = true
                    runCatching { app.unbindService(this) }
                }

                override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                    if (done) return
                    done = true
                    val s = IUnboundTunnel.Stub.asInterface(binder)
                    io.execute {
                        val r = runCatching { block(s) }.getOrNull()
                        main.post {
                            onResult(r)
                            finish()
                        }
                    }
                }

                override fun onServiceDisconnected(name: ComponentName?) {
                    if (!done) {
                        onResult(null)
                        finish()
                    }
                }

                override fun onBindingDied(name: ComponentName) = onServiceDisconnected(name)

                override fun onNullBinding(name: ComponentName) = onServiceDisconnected(name)
            }
        val intent = Intent(Unbound.ACTION_BIND_TUNNEL).setPackage(Unbound.PKG_TUNNEL)
        val bound = runCatching { app.bindService(intent, conn, Context.BIND_AUTO_CREATE) }.getOrDefault(false)
        if (!bound) {
            runCatching { app.unbindService(conn) }
            onResult(null)
            return
        }
        main.postDelayed({ conn.onServiceDisconnected(null) }, BIND_TIMEOUT_MS)
    }
}
