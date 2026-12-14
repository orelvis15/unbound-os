package com.neomambi.unbound.ref.status

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.text.format.Formatter
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import com.neomambi.unbound.common.IUnboundTunnel
import com.neomambi.unbound.common.TunnelStatus
import com.neomambi.unbound.common.Unbound

/** Variante A de APP-1 y APP-6: misma pantalla que rust/apps/settings. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Surface(color = MaterialTheme.colorScheme.surface) {
                    StatusScreen()
                }
            }
        }
    }
}

private const val UNVERIFIED = "Sin verificar"
private const val TUNNEL_MISSING = "El servicio de túnel no está disponible."
private const val WAITING = "Conectando con el servicio de túnel…"
private const val ISOLATION_YES = "Circuitos Tor separados por aplicación."
private const val ISOLATION_NO = "Sin separación fiable de circuitos por aplicación."
private const val NO_ENGINE = "El motor de red no está instalado: el tráfico permanece bloqueado."
private const val NO_LOCKDOWN = "El sistema no está bloqueando conexiones sin VPN. Actívalo en Ajustes → Red → " +
    "VPN → Unbound: «VPN siempre activa» y «Bloquear conexiones sin VPN»."

private const val OPEN_VPN_SETTINGS = "Abrir ajustes de VPN"
private const val CONFIRM_MODE_MSG = "El tráfico quedará bloqueado mientras se conecta y verifica el nuevo modo. " +
    "Nunca se cambia de modo sin tu confirmación."
private const val CONFIRM = "Cambiar"
private const val CANCEL = "Cancelar"
private const val NOT_CONFIGURED = "Modo guardado, pero sin configuración VPN: el tráfico sigue bloqueado."
private const val DEVICE_KEY = "Clave pública WireGuard del equipo"
private const val DEVICE_KEY_COPIED = "Clave copiada"
private const val NO_KEY = "—"

/** Orden de las opciones, como en la app Java. */
private val MODES = listOf(
    IUnboundTunnel.MODE_TOR to "mode-tor",
    IUnboundTunnel.MODE_VPN to "mode-vpn",
    IUnboundTunnel.MODE_LOCAL to "mode-local",
    IUnboundTunnel.MODE_BLOCK to "mode-block",
)

private fun modeName(mode: Int) = when (mode) {
    1 -> "Tor (recomendado)"
    2 -> "VPN rápida (WireGuard)"
    3 -> "Solo malla"
    else -> "Bloquear todo"
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun StatusScreen() {
    val context = LocalContext.current
    // Nada verificado sobrevive a la recreación: estado no guardable.
    var link by remember { mutableStateOf<Link>(Link.Waiting) }
    // El diálogo abierto sí (rememberSaveable).
    var pending by rememberSaveable { mutableStateOf<Int?>(null) }
    var deviceKey by remember { mutableStateOf<Pair<Int, String>?>(null) }
    // Vinculado mientras la pantalla está iniciada, como la guía de servicios vinculados.
    LifecycleStartEffect(Unit) {
        val l = TunnelLink(context.applicationContext) { link = it }
        l.open()
        onStopOrDispose { l.close() }
    }
    val title = MaterialTheme.typography.titleLarge
    Column(
        modifier = Modifier
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true }
            .fillMaxSize()
            .padding(24.dp)
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            "Unbound",
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier.semantics { heading() }.testTag("app"),
        )
        Text("Estado", style = title, modifier = Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() })
        val l = link
        Text(
            if (l is Link.Verified) TunnelStatus.label(l.status.state) else UNVERIFIED,
            style = title,
            modifier = Modifier.testTag("state").semantics { liveRegion = LiveRegionMode.Polite },
        )
        when (l) {
            Link.Waiting -> Body("cause", WAITING)
            Link.Unverified -> Body("cause", TUNNEL_MISSING)
            is Link.Verified -> {
                val st = l.status
                val cause = TunnelStatus.describeWithLastFailure(st.state, st.cause, st.lastFailure)
                if (cause.isNotEmpty()) Body("cause", cause)
                Text(
                    "Recibido ${Formatter.formatShortFileSize(context, st.bytesIn)} · " +
                        "Enviado ${Formatter.formatShortFileSize(context, st.bytesOut)} · " +
                        "Descartado ${st.droppedPackets} paquetes",
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.testTag("counters"),
                )
                if (st.state == TunnelStatus.STATE_READY_TOR) {
                    Body("isolation", if (st.perAppIsolation) ISOLATION_YES else ISOLATION_NO)
                }
                if (!st.engineAvailable) {
                    Body("warning", NO_ENGINE)
                } else if (!st.lockdown) {
                    Body("warning", NO_LOCKDOWN)
                    Button(
                        onClick = { startOrIgnore(context, Intent(Settings.ACTION_VPN_SETTINGS)) },
                        modifier = Modifier.testTag("open-vpn"),
                    ) { Text(OPEN_VPN_SETTINGS) }
                }
                Text("Modo", style = title, modifier = Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() })
                Column(Modifier.selectableGroup().testTag("modes")) {
                    for ((mode, tag) in MODES) {
                        ModeOption(tag, modeName(mode), st.requestedMode == mode) {
                            // Elegir el modo vigente no pide nada (RadioGroup no avisa).
                            if (mode != st.requestedMode && pending == null) pending = mode
                        }
                    }
                }
                // Como la app Java al conectar: la clave se lee en cada vinculación nueva.
                LaunchedEffect(l.epoch) {
                    val epoch = l.epoch
                    TunnelCalls.call(context, { it.devicePublicKey ?: "" }) { key ->
                        deviceKey = epoch to (key?.takeIf { it.isNotEmpty() } ?: NO_KEY)
                    }
                }
                Text(DEVICE_KEY, style = title, modifier = Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() })
                val key = deviceKey?.takeIf { it.first == l.epoch }?.second ?: NO_KEY
                Text(
                    key,
                    style = MaterialTheme.typography.bodyLarge,
                    modifier = Modifier
                        .clickable {
                            if (key.length > 2) {
                                context.getSystemService(ClipboardManager::class.java)
                                    .setPrimaryClip(ClipData.newPlainText("wg", key))
                                Toast.makeText(context, DEVICE_KEY_COPIED, Toast.LENGTH_SHORT).show()
                            }
                        }
                        .testTag("device-key"),
                )
            }
        }
        pending?.let { mode ->
            AlertDialog(
                onDismissRequest = { pending = null },
                // El diálogo es otra composición: las etiquetas de prueba se
                // publican como id también dentro de su ventana.
                modifier = Modifier.semantics { testTagsAsResourceId = true },
                confirmButton = {
                    TextButton(
                        onClick = {
                            // Una confirmación, un cambio: se lee el estado al pulsar, no el
                            // capturado al componer; un segundo toque antes de que la ventana
                            // se cierre ya lo encuentra vacío.
                            pending?.let { m ->
                                pending = null
                                setMode(context, m)
                            }
                        },
                        modifier = Modifier.testTag("confirm"),
                    ) { Text(CONFIRM) }
                },
                dismissButton = {
                    TextButton(onClick = { pending = null }, modifier = Modifier.testTag("dismiss")) { Text(CANCEL) }
                },
                title = { Text("¿Cambiar a ${modeName(mode)}?", modifier = Modifier.testTag("dialog-title")) },
                text = { Text(CONFIRM_MODE_MSG, modifier = Modifier.testTag("dialog-text")) },
            )
        }
    }
}

/** requestModeChangeNonce + setMode, con los mismos avisos que la app Java. */
private fun setMode(context: android.content.Context, mode: Int) {
    TunnelCalls.call(context, { s -> s.setMode(mode, s.requestModeChangeNonce()) }) { r ->
        when (r) {
            null -> Toast.makeText(context, TUNNEL_MISSING, Toast.LENGTH_LONG).show()
            IUnboundTunnel.RESULT_NOT_CONFIGURED -> Toast.makeText(context, NOT_CONFIGURED, Toast.LENGTH_LONG).show()
            IUnboundTunnel.RESULT_NEEDS_CONSENT ->
                startOrIgnore(context, Intent(Unbound.ACTION_VPN_CONSENT).setPackage(Unbound.PKG_TUNNEL))
            else -> {}
        }
    }
}

private fun startOrIgnore(context: android.content.Context, intent: Intent) {
    runCatching { context.startActivity(intent) }
}

@Composable
private fun ModeOption(tag: String, label: String, selected: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .height(56.dp)
            .selectable(selected = selected, onClick = onClick, role = Role.RadioButton)
            .testTag(tag)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = null)
        Text(label, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(start = 16.dp))
    }
}

@Composable
private fun Body(tag: String, text: String) {
    Text(text, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.testTag(tag))
}
