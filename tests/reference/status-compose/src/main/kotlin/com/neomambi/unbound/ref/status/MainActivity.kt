package com.neomambi.unbound.ref.status

import android.os.Bundle
import android.text.format.Formatter
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import com.neomambi.unbound.common.TunnelStatus

/** Variante A de APP-1: misma pantalla que rust/apps/settings. */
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
                }
                Text("Modo", style = title, modifier = Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() })
                Body("mode", modeName(st.requestedMode))
            }
        }
    }
}

@Composable
private fun Body(tag: String, text: String) {
    Text(text, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.testTag(tag))
}
