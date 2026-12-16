package com.neomambi.unbound.ref.status

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.text.format.Formatter
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.runtime.mutableIntStateOf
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

/** Variante A de APP-1, APP-6 y APP-8: misma pantalla que rust/apps/settings. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Surface(color = MaterialTheme.colorScheme.surface) {
                    SettingsApp()
                }
            }
        }
    }
}

private const val UNVERIFIED = "Sin verificar"
internal const val TUNNEL_MISSING = "El servicio de túnel no está disponible."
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
internal const val CANCEL = "Cancelar"
private const val NOT_CONFIGURED = "Modo guardado, pero sin configuración VPN: el tráfico sigue bloqueado."
private const val DEVICE_KEY = "Clave pública WireGuard del equipo"
private const val DEVICE_KEY_COPIED = "Clave copiada"
private const val NO_KEY = "—"
private const val IMPORT_CONFIG = "Importar configuración firmada"
private const val IMPORT_OK = "Configuración importada y verificada."
private const val IMPORT_BAD_SIGNATURE = "Firma no válida: no se importó nada."
private const val IMPORT_EXPIRED = "Configuración vencida o reloj incorrecto."
private const val IMPORT_INVALID = "Archivo no válido."

private const val SETUP_TITLE = "Bienvenido a Unbound OS"
private const val SETUP_INTRO = "Este teléfono arranca bloqueado: ninguna aplicación sale a Internet hasta que " +
    "elijas cómo protegerla y la conexión se verifique."
private const val SETUP_CHOOSE = "Elige cómo salir a Internet"
private const val SETUP_LIMITS = "Límites: las llamadas, SMS y el módem quedan fuera del túnel. El operador ve que " +
    "usas un túnel, cuándo y cuánto. Iniciar sesión en una cuenta con tu identidad anula el anonimato."
private const val SETUP_CONTINUE = "Continuar"
private const val NEEDS_CONSENT = "Hace falta autorizar la VPN de Unbound."
private const val MESH_TITLE = "Malla local"
private const val MESH_OPEN = "Abrir mensajes locales"
private const val MESH_UNAVAILABLE = "Servicio de malla no disponible."

/** Modos del asistente y su descripción, como activity_setup.xml. */
private val SETUP_MODES = listOf(
    Triple(
        IUnboundTunnel.MODE_TOR,
        "setup-tor",
        "Mayor anonimato: el destino no ve tu dirección y la red no ve el destino. Más lento. Solo TCP: " +
            "las videollamadas y algunas apps pueden fallar.",
    ),
    Triple(
        IUnboundTunnel.MODE_VPN,
        "setup-vpn",
        "Más velocidad y compatibilidad. El proveedor VPN ve tu dirección y los destinos. Requiere importar " +
            "una configuración firmada.",
    ),
    Triple(IUnboundTunnel.MODE_LOCAL, "setup-local", "Sin Internet. Solo mensajes con teléfonos cercanos."),
)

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

/** Asistente la primera vez (misma preferencia que la app Java) y después Ajustes. */
@Composable
fun SettingsApp() {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("ui", android.content.Context.MODE_PRIVATE) }
    var setupDone by remember { mutableStateOf(prefs.getBoolean("setup_done", false)) }
    var bridges by remember { mutableStateOf<Bridges?>(null) }
    var editing by rememberSaveable { mutableStateOf(false) }
    // La elección del asistente se conserva al ir a los puentes y volver.
    var choice by rememberSaveable { mutableIntStateOf(IUnboundTunnel.MODE_TOR) }
    val readBridges = { Bridges.read(context) { bridges = it } }
    LaunchedEffect(Unit) { readBridges() }
    when {
        editing -> BridgesScreen(bridges) { changed ->
            editing = false
            if (changed) readBridges()
        }
        setupDone -> StatusScreen(bridges, readBridges) { editing = true }
        else -> SetupScreen(choice, { choice = it }, bridges, { editing = true }) {
            prefs.edit().putBoolean("setup_done", true).apply()
            setupDone = true
        }
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
private fun SetupScreen(
    choice: Int,
    onChoice: (Int) -> Unit,
    bridges: Bridges?,
    onBridges: () -> Unit,
    onDone: () -> Unit,
) {
    val context = LocalContext.current
    var consenting by remember { mutableStateOf(false) }
    val consent = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        consenting = false
        if (r.resultCode == android.app.Activity.RESULT_OK) {
            val mode = choice
            TunnelCalls.call(context, { s -> s.setMode(mode, s.requestModeChangeNonce()) }) { code ->
                when (code) {
                    null -> Toast.makeText(context, TUNNEL_MISSING, Toast.LENGTH_LONG).show()
                    IUnboundTunnel.RESULT_NEEDS_CONSENT ->
                        Toast.makeText(context, NEEDS_CONSENT, Toast.LENGTH_LONG).show()
                    IUnboundTunnel.RESULT_NOT_CONFIGURED -> {
                        Toast.makeText(context, NOT_CONFIGURED, Toast.LENGTH_LONG).show()
                        onDone()
                    }
                    else -> onDone()
                }
            }
        } else {
            Toast.makeText(context, NEEDS_CONSENT, Toast.LENGTH_LONG).show()
        }
    }
    Column(
        modifier = Modifier
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true }
            .fillMaxSize()
            .padding(24.dp)
            .verticalScroll(rememberScrollState()),
    ) {
        Text(
            SETUP_TITLE,
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier.semantics { heading() }.testTag("setup-title"),
        )
        Text(
            SETUP_INTRO,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.padding(top = 12.dp).testTag("setup-intro"),
        )
        Text(
            SETUP_CHOOSE,
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() }.testTag("setup-choose"),
        )
        Column(Modifier.selectableGroup().testTag("setup-modes")) {
            for ((mode, tag, desc) in SETUP_MODES) {
                ModeOption(tag, modeName(mode), choice == mode) { onChoice(mode) }
                // Debajo de la etiqueta, como el TextView con paddingStart de la app Java.
                Text(
                    desc,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(start = 48.dp, bottom = 8.dp).testTag("$tag-desc"),
                )
            }
        }
        BridgesSetup(bridges, onBridges)
        Text(
            SETUP_LIMITS,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.padding(top = 16.dp).testTag("setup-limits"),
        )
        Button(
            onClick = {
                if (!consenting) {
                    consenting = true
                    runCatching {
                        consent.launch(Intent(Unbound.ACTION_VPN_CONSENT).setPackage(Unbound.PKG_TUNNEL))
                    }.onFailure {
                        consenting = false
                        Toast.makeText(context, TUNNEL_MISSING, Toast.LENGTH_LONG).show()
                    }
                }
            },
            modifier = Modifier.fillMaxWidth().padding(top = 24.dp).testTag("setup-continue"),
        ) { Text(SETUP_CONTINUE) }
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun StatusScreen(bridges: Bridges?, onReadBridges: () -> Unit, onBridges: () -> Unit) {
    val context = LocalContext.current
    // Nada verificado sobrevive a la recreación: estado no guardable.
    var link by remember { mutableStateOf<Link>(Link.Waiting) }
    // El diálogo abierto sí (rememberSaveable).
    var pending by rememberSaveable { mutableStateOf<Int?>(null) }
    var deviceKey by remember { mutableStateOf<Pair<Int, String>?>(null) }
    // Salida por la malla: (vinculación, activado) según el túnel.
    var meshEgress by remember { mutableStateOf<Pair<Int, Boolean>?>(null) }
    var meshEgressBusy by remember { mutableStateOf(false) }
    var shareConfirming by remember { mutableStateOf(false) }
    var shareBusy by remember { mutableStateOf(false) }
    // Registrado siempre, no solo con el estado verificado: el documento llega
    // aunque la actividad se haya recreado o el proceso haya muerto con el
    // selector delante (ActivityResultRegistry guarda la petición y lo entrega
    // al registrarse de nuevo).
    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) Imports.importFrom(context, uri, onReadBridges)
    }
    // Vinculado mientras la pantalla está iniciada, como la guía de servicios vinculados.
    LifecycleStartEffect(Unit) {
        val l = TunnelLink(context.applicationContext) { link = it }
        l.open()
        onStopOrDispose { l.close() }
    }
    var mesh by remember { mutableStateOf<MeshCounts?>(null) }
    LifecycleStartEffect(Unit) {
        val m = MeshLink(context.applicationContext) { mesh = it }
        m.open()
        onStopOrDispose { m.close() }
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
                Button(
                    onClick = {
                        runCatching { importer.launch(arrayOf("*/*")) }
                            .onFailure { Toast.makeText(context, IMPORT_INVALID, Toast.LENGTH_LONG).show() }
                    },
                    // Como el Button de la app Java: a todo lo ancho y 16 dp por encima.
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("import"),
                ) { Text(IMPORT_CONFIG) }
                // Un bloqueo por los puentes cambia lo que dice su sección.
                LaunchedEffect(l.epoch, st.cause.takeIf { it.startsWith("bridges-") }) { onReadBridges() }
                BridgesSection(bridges, onBridges)
                // Como la app Java al conectar: la clave se lee en cada vinculación nueva.
                LaunchedEffect(l.epoch) {
                    val epoch = l.epoch
                    TunnelCalls.call(context, { it.devicePublicKey ?: "" }) { key ->
                        deviceKey = epoch to (key?.takeIf { it.isNotEmpty() } ?: NO_KEY)
                    }
                    // La salida por la malla, también en cada vinculación (null con un túnel anterior).
                    TunnelCalls.call(context, { if (it.apiVersion >= 3) it.meshEgress else null }) { on ->
                        if ((link as? Link.Verified)?.epoch == epoch) meshEgress = on?.let { epoch to it }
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
        // Malla local: independiente del túnel, como en la app Java.
        Text(MESH_TITLE, style = title, modifier = Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() })
        val m = mesh
        Body(
            "mesh-summary",
            if (m == null) {
                MESH_UNAVAILABLE
            } else {
                "${m.contacts} contactos verificados. Cola: ${m.own} propios, ${m.relay} de otros " +
                    "(${Formatter.formatShortFileSize(context, m.bytes)}). " +
                    "Reenvío para otros: ${if (m.relaying) "activado" else "desactivado"}."
            },
        )
        val meshIntent = remember { context.packageManager.getLaunchIntentForPackage(Unbound.PKG_MESH) }
        Button(
            onClick = { meshIntent?.let { startOrIgnore(context, it) } },
            enabled = meshIntent != null,
            modifier = Modifier.testTag("mesh-open"),
        ) { Text(MESH_OPEN) }
        val epoch = (link as? Link.Verified)?.epoch
        val useMesh = meshEgress?.takeIf { it.first == epoch }?.second
        val share = m?.share
        fun requestShare(on: Boolean) {
            shareBusy = true
            MeshCalls.allowEgress(context, on) { ok ->
                shareBusy = false
                if (ok) {
                    // Hasta la siguiente lectura, lo pedido (con la cuota entera).
                    mesh = mesh?.let { c ->
                        c.copy(share = c.share?.let { s ->
                            s.copy(active = on, used = 0, quota = if (on) EGRESS_QUOTA else s.quota)
                        })
                    }
                } else {
                    Toast.makeText(context, EGRESS_MESH_MISSING, Toast.LENGTH_LONG).show()
                }
            }
        }
        MeshEgressSection(
            useMesh = useMesh,
            useEnabled = useMesh != null && !meshEgressBusy,
            onUse = { on ->
                if (useMesh != null && on != useMesh && !meshEgressBusy) {
                    meshEgressBusy = true
                    TunnelCalls.call(context, { s ->
                        if (s.apiVersion < 3) {
                            null
                        } else {
                            s.setMeshEgress(on)
                            s.meshEgress
                        }
                    }) { r ->
                        meshEgressBusy = false
                        val now = (link as? Link.Verified)?.epoch
                        when {
                            r == null -> Toast.makeText(context, TUNNEL_MISSING, Toast.LENGTH_LONG).show()
                            now != null -> meshEgress = now to r
                        }
                    }
                }
            },
            share = share,
            shareEnabled = share != null && !shareBusy,
            onShare = { on ->
                if (share != null && share.active != on && !shareBusy) {
                    // Gasta datos y batería de quien comparte: primero se avisa.
                    if (on) shareConfirming = true else requestShare(false)
                }
            },
        )
        if (shareConfirming && share != null) {
            AlertDialog(
                onDismissRequest = { shareConfirming = false },
                modifier = Modifier.semantics { testTagsAsResourceId = true },
                confirmButton = {
                    TextButton(
                        onClick = {
                            // Una confirmación, una petición.
                            if (shareConfirming) {
                                shareConfirming = false
                                requestShare(true)
                            }
                        },
                        modifier = Modifier.testTag("confirm"),
                    ) { Text(EGRESS_SHARE_CONFIRM) }
                },
                dismissButton = {
                    TextButton(onClick = { shareConfirming = false }, modifier = Modifier.testTag("dismiss")) { Text(CANCEL) }
                },
                title = { Text(EGRESS_SHARE_TITLE, modifier = Modifier.testTag("dialog-title")) },
                text = { Text(EGRESS_SHARE_MSG, modifier = Modifier.testTag("dialog-text")) },
            )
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

/** Lectura del documento y importConfig, con los mismos avisos que la app Java. */
private object Imports {
    /** MAX_IMPORT de la app Java. */
    private const val MAX_IMPORT = 64 * 1024
    private val io = java.util.concurrent.Executors.newSingleThreadExecutor()
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun importFrom(context: android.content.Context, uri: android.net.Uri, onImported: () -> Unit) {
        val app = context.applicationContext
        io.execute {
            val raw = runCatching { app.contentResolver.openInputStream(uri)?.use { readLimited(it) } }.getOrNull()
            main.post {
                if (raw == null) {
                    Toast.makeText(app, IMPORT_INVALID, Toast.LENGTH_LONG).show()
                } else {
                    TunnelCalls.call(app, { it.importConfig(raw) }) { r ->
                        val text = when (r) {
                            null -> TUNNEL_MISSING
                            IUnboundTunnel.RESULT_OK -> {
                                // El paquete puede traer o quitar puentes.
                                onImported()
                                IMPORT_OK
                            }
                            IUnboundTunnel.RESULT_BAD_SIGNATURE -> IMPORT_BAD_SIGNATURE
                            IUnboundTunnel.RESULT_EXPIRED -> IMPORT_EXPIRED
                            else -> IMPORT_INVALID
                        }
                        Toast.makeText(app, text, Toast.LENGTH_LONG).show()
                    }
                }
            }
        }
    }

    /** Como mucho MAX_IMPORT bytes; null si el documento es mayor. */
    private fun readLimited(input: java.io.InputStream): ByteArray? {
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(8192)
        while (true) {
            val n = input.read(buf)
            if (n < 0) return out.toByteArray()
            if (out.size() + n > MAX_IMPORT) return null
            out.write(buf, 0, n)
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
