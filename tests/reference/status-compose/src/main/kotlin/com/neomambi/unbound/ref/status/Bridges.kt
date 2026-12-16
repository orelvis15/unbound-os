package com.neomambi.unbound.ref.status

import android.content.Context
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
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
import com.neomambi.unbound.common.IUnboundTunnel

/** Puentes de Tor: la misma sección y la misma pantalla que rust/apps/settings/src/bridges.rs. */
data class Bridges(val plan: Int, val count: Int, val own: String) {
    val summary: String
        get() = when (plan) {
            IUnboundTunnel.BRIDGES_DIRECT ->
                "Sin puentes: Tor se conecta directamente y tu red puede ver que lo usas."
            IUnboundTunnel.BRIDGES_OWN ->
                if (count == 1) "Tor sale por un puente tuyo." else "Tor sale por $count puentes tuyos."
            IUnboundTunnel.BRIDGES_BUNDLE ->
                if (count == 1) {
                    "Tor sale por un puente de la configuración firmada."
                } else {
                    "Tor sale por $count puentes de la configuración firmada."
                }
            IUnboundTunnel.BRIDGES_LOCKED -> "Desbloquea el teléfono para leer los puentes."
            IUnboundTunnel.BRIDGES_EXPIRED ->
                "Los puentes venían en una configuración que ya no está vigente: Tor está bloqueado hasta que añadas otros o dejes de usarlos."
            IUnboundTunnel.BRIDGES_LOST ->
                "Los puentes que usabas ya no están: Tor está bloqueado hasta que añadas otros o dejes de usarlos."
            else -> ""
        }

    val canClear: Boolean
        get() = plan == IUnboundTunnel.BRIDGES_OWN || plan == IUnboundTunnel.BRIDGES_EXPIRED ||
            plan == IUnboundTunnel.BRIDGES_LOST

    companion object {
        fun read(context: Context, onResult: (Bridges?) -> Unit) = TunnelCalls.call(context, { s ->
            val state = s.torBridgeState
            Bridges(state[0], state[1], s.torBridges)
        }, onResult)
    }
}

private const val TITLE = "Puentes de Tor"
private const val ADD = "Añadir puentes"
private const val CHANGE = "Cambiar puentes"
private const val SETUP_ADD = "¿Tu red bloquea Tor? Añade puentes"
private const val INTRO =
    "Si tu red bloquea Tor, o no quieres que vea que lo usas, un puente te conecta por una " +
        "dirección que no está en la lista pública. Pega los que te dieron, uno por línea: " +
        "sirven los webtunnel, los obfs4, los snowflake y los directos."
private const val WHERE =
    "Para conseguirlos desde otro dispositivo: la web bridges.torproject.org, el bot " +
        "@GetBridgesBot de Telegram o un correo a bridges@torproject.org desde Gmail o Riseup."
private const val HINT = "obfs4 dirección:puerto huella cert=… iat-mode=0"
private const val SAVE = "Guardar"
private const val CLEAR = "Dejar de usar puentes"
private const val SAVED = "Puentes guardados: Tor solo saldrá a través de ellos."
private const val CLEARED = "Puentes quitados."
private const val CLEAR_TITLE = "¿Dejar de usar puentes?"
private const val CLEAR_MSG =
    "Tor usará los de la configuración firmada, si los trae. Si no, se conectará " +
        "directamente: tu red podrá ver que usas Tor y quizá lo bloquee."

private fun errorText(reason: Int, line: Int): String {
    val why = when (reason) {
        1 -> "Pega al menos un puente."
        2 -> "Es demasiado largo para ser un puente."
        3 -> "Hay más de 64 puentes."
        4 -> "No es la línea de un puente."
        5 -> "Este tipo de puente aún no funciona aquí. Pide puentes webtunnel, obfs4 o snowflake."
        6 -> "Falta la dirección IP con su puerto, o no es válida."
        7 -> "Falta la huella de 40 caracteres, o está cortada."
        8 -> "Falta «cert=», o está cortado. Copia la línea entera."
        9 -> "Sobra algo en la línea, o está repetido."
        10 -> "No se pudieron guardar. Desbloquea el teléfono y prueba otra vez."
        11 -> "Falta la dirección web («url=https://…»), o no es válida."
        12 -> "Faltan los servidores («ice=stun:…»), o no son válidos."
        else -> "No se aceptan estos puentes."
    }
    return if (line > 0) "Línea $line: $why" else why
}

/** Sección de la pantalla principal. */
@Composable
fun BridgesSection(bridges: Bridges?, onOpen: () -> Unit) {
    Text(
        TITLE,
        style = MaterialTheme.typography.titleLarge,
        modifier = Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() },
    )
    if (bridges != null) BridgesSummary(bridges, Modifier)
    Button(onClick = onOpen, modifier = Modifier.testTag("bridges-open")) {
        Text(if (bridges != null && bridges.plan != IUnboundTunnel.BRIDGES_DIRECT) CHANGE else ADD)
    }
}

/** Enlace del asistente. */
@Composable
fun BridgesSetup(bridges: Bridges?, onOpen: () -> Unit) {
    val used = bridges != null && bridges.plan != IUnboundTunnel.BRIDGES_DIRECT
    if (used) BridgesSummary(bridges, Modifier.padding(top = 8.dp))
    TextButton(onClick = onOpen, modifier = Modifier.testTag("bridges-open")) { Text(if (used) CHANGE else SETUP_ADD) }
}

@Composable
private fun BridgesSummary(bridges: Bridges, modifier: Modifier) {
    Text(bridges.summary, style = MaterialTheme.typography.bodyLarge, modifier = modifier.testTag("bridges-summary"))
}

/** La pantalla para pegarlos. [onClose] recibe `true` si cambiaron. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun BridgesScreen(bridges: Bridges?, onClose: (Boolean) -> Unit) {
    val context = LocalContext.current
    var text by rememberSaveable { mutableStateOf(bridges?.own ?: "") }
    var touched by rememberSaveable { mutableStateOf(false) }
    var reason by rememberSaveable { mutableStateOf(0) }
    var line by rememberSaveable { mutableStateOf(0) }
    var clearing by rememberSaveable { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(bridges) { if (!touched && bridges != null) text = bridges.own }
    BackHandler { onClose(false) }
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
            TITLE,
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier.semantics { heading() }.testTag("bridges-heading"),
        )
        Text(INTRO, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.testTag("bridges-intro"))
        Text(WHERE, style = MaterialTheme.typography.bodySmall, modifier = Modifier.testTag("bridges-where"))
        OutlinedTextField(
            value = text,
            onValueChange = {
                text = it
                touched = true
            },
            placeholder = { Text(HINT) },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
            modifier = Modifier.fillMaxWidth().testTag("bridges-field"),
        )
        if (reason != 0) {
            Text(
                errorText(reason, line),
                style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier.testTag("bridges-error").semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        Button(
            onClick = {
                busy = true
                reason = 0
                val lines = text
                TunnelCalls.call(context, { it.setTorBridges(lines) }) { r ->
                    busy = false
                    when {
                        r == null -> Toast.makeText(context, TUNNEL_MISSING, Toast.LENGTH_LONG).show()
                        r[0] == IUnboundTunnel.BRIDGE_OK -> {
                            Toast.makeText(context, SAVED, Toast.LENGTH_LONG).show()
                            onClose(true)
                        }
                        else -> {
                            reason = r[0]
                            line = r[1]
                        }
                    }
                }
            },
            enabled = !busy,
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("bridges-save"),
        ) { Text(SAVE) }
        if (bridges?.canClear == true) {
            TextButton(
                onClick = { clearing = true },
                enabled = !busy,
                modifier = Modifier.testTag("bridges-clear"),
            ) { Text(CLEAR) }
        }
        TextButton(onClick = { onClose(false) }, modifier = Modifier.testTag("bridges-cancel")) { Text(CANCEL) }
    }
    if (clearing) {
        AlertDialog(
            onDismissRequest = { clearing = false },
            modifier = Modifier.semantics { testTagsAsResourceId = true },
            confirmButton = {
                TextButton(
                    onClick = {
                        if (clearing) {
                            clearing = false
                            busy = true
                            TunnelCalls.call(context, { it.clearTorBridges() }) { r ->
                                busy = false
                                when (r) {
                                    null -> Toast.makeText(context, TUNNEL_MISSING, Toast.LENGTH_LONG).show()
                                    IUnboundTunnel.RESULT_OK -> {
                                        Toast.makeText(context, CLEARED, Toast.LENGTH_LONG).show()
                                        onClose(true)
                                    }
                                    else -> {
                                        reason = IUnboundTunnel.BRIDGE_STORAGE
                                        line = 0
                                    }
                                }
                            }
                        }
                    },
                    modifier = Modifier.testTag("confirm"),
                ) { Text(CLEAR) }
            },
            dismissButton = {
                TextButton(onClick = { clearing = false }, modifier = Modifier.testTag("dismiss")) { Text(CANCEL) }
            },
            title = { Text(CLEAR_TITLE, modifier = Modifier.testTag("dialog-title")) },
            text = { Text(CLEAR_MSG, modifier = Modifier.testTag("dialog-text")) },
        )
    }
}
