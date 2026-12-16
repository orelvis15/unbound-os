package com.neomambi.unbound.ref.status

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.neomambi.unbound.common.IUnboundMesh
import com.neomambi.unbound.common.Unbound
import org.json.JSONObject
import java.util.concurrent.Executors

// Salida a Tor por la malla: los mismos textos y reglas que
// rust/apps/settings/src/egress.rs.

internal const val EGRESS_USE = "Sin red, salir a Tor por un contacto"
internal const val EGRESS_USE_HELP = "En modo Tor, si el teléfono se queda sin red, Tor sale por un contacto " +
    "verificado de la malla que comparta su conexión. Tu contacto ve cuánto tráfico pasa, pero no qué es ni adónde va."
internal const val EGRESS_SHARE = "Compartir mi conexión con mis contactos"
internal const val EGRESS_SHARE_HELP = "Tus contactos verificados que se queden sin red podrán salir a Tor por " +
    "este teléfono. Solo llegan a relés de Tor: no ves lo que hacen."
internal const val EGRESS_SHARE_TITLE = "¿Compartir tu conexión?"
internal const val EGRESS_SHARE_MSG = "Durante 24 horas y hasta 200 MB, tus contactos verificados que no tengan " +
    "red podrán salir a Tor por este teléfono. Gasta tus datos y tu batería, y tu red verá más tráfico de Tor. " +
    "No ves lo que hacen, ni ellos lo que haces tú."
internal const val EGRESS_SHARE_CONFIRM = "Compartir"
internal const val EGRESS_MESH_MISSING = "No se pudo cambiar: el servicio de malla no responde."
internal const val EGRESS_QUOTA = 200_000_000L
internal const val EGRESS_DURATION_MS = 24L * 60 * 60 * 1000

/** Salida por la malla según el servicio (`getEgressJson`). */
data class EgressShare(val active: Boolean, val quota: Long, val used: Long, val expiresAt: Long)

/** null si el servicio no tiene salida por la malla. */
internal fun egressOf(m: IUnboundMesh): EgressShare? =
    runCatching {
        if (m.apiVersion < 3) return@runCatching null
        val e = JSONObject(m.egressJson)
        if (!e.optBoolean("available")) return@runCatching null
        EgressShare(e.optBoolean("active"), e.optLong("quota_bytes"), e.optLong("used_bytes"), e.optLong("expires_at"))
    }.getOrNull()

internal fun megabytes(b: Long): String {
    val n = maxOf(b, 0) / 1_000_000
    return if (n == 0L && b > 0) "menos de 1 MB" else "$n MB"
}

@Composable
fun MeshEgressSection(
    useMesh: Boolean?,
    useEnabled: Boolean,
    onUse: (Boolean) -> Unit,
    share: EgressShare?,
    shareEnabled: Boolean,
    onShare: (Boolean) -> Unit,
) {
    SwitchRow("egress-use", EGRESS_USE, useMesh == true, useEnabled, onUse)
    Text(EGRESS_USE_HELP, style = MaterialTheme.typography.bodySmall, modifier = Modifier.testTag("egress-use-help"))
    SwitchRow("egress-share", EGRESS_SHARE, share?.active == true, shareEnabled, onShare)
    val line = share?.takeIf { it.active }?.let { "Compartiendo: ${megabytes(it.used)} de ${megabytes(it.quota)} usados." }
    Text(
        if (line != null) "$EGRESS_SHARE_HELP $line" else EGRESS_SHARE_HELP,
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.testTag("egress-share-help"),
    )
}

@Composable
private fun SwitchRow(tag: String, label: String, checked: Boolean, enabled: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            // Como el Switch de Android de rust/apps/settings: alto táctil mínimo de Material.
            .heightIn(min = 48.dp)
            .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onChange)
            .testTag(tag),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, modifier = Modifier.weight(1f))
        Switch(checked = checked, onCheckedChange = null, enabled = enabled)
    }
}

/**
 * `allowEgress` con su propia vinculación, como la orden del anfitrión de
 * apps/ui-settings: el vencimiento lo pone el reloj de aquí. `onResult(false)`
 * si no se pudo atender.
 */
object MeshCalls {
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private const val BIND_TIMEOUT_MS = 10_000L

    fun allowEgress(context: Context, on: Boolean, onResult: (Boolean) -> Unit) {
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
                    val m = IUnboundMesh.Stub.asInterface(binder)
                    io.execute {
                        val ok =
                            runCatching {
                                if (m.apiVersion < 3) return@runCatching false
                                if (on) {
                                    m.allowEgress(true, EGRESS_QUOTA, System.currentTimeMillis() + EGRESS_DURATION_MS)
                                } else {
                                    m.allowEgress(false, 0, 0)
                                }
                                true
                            }.getOrDefault(false)
                        main.post {
                            onResult(ok)
                            finish()
                        }
                    }
                }

                override fun onServiceDisconnected(name: ComponentName?) {
                    if (!done) {
                        onResult(false)
                        finish()
                    }
                }

                override fun onBindingDied(name: ComponentName) = onServiceDisconnected(name)

                override fun onNullBinding(name: ComponentName) = onServiceDisconnected(name)
            }
        val intent = Intent(Unbound.ACTION_BIND_MESH).setPackage(Unbound.PKG_MESH)
        val bound = runCatching { app.bindService(intent, conn, Context.BIND_AUTO_CREATE) }.getOrDefault(false)
        if (!bound) {
            runCatching { app.unbindService(conn) }
            onResult(false)
            return
        }
        main.postDelayed({ conn.onServiceDisconnected(null) }, BIND_TIMEOUT_MS)
    }
}
