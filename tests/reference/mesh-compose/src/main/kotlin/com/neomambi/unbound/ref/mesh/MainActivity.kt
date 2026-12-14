package com.neomambi.unbound.ref.mesh

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PersistableBundle
import android.text.format.DateFormat
import android.text.format.Formatter
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import com.neomambi.unbound.common.IUnboundMesh
import java.nio.charset.StandardCharsets

/** Variante A de APP-7: las pantallas de rust/apps/mesh con Compose + Material 3. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Surface(color = MaterialTheme.colorScheme.surface) {
                    MeshApp()
                }
            }
        }
    }
}

private const val RELAY_QUOTA = 2L * 1024 * 1024
private const val RELAY_DURATION = 24L * 3600 * 1000
private const val DISCOVERY_DURATION = 10L * 60 * 1000
private const val MAX_IMAGE = 32 * 1024 * 1024

/** Diálogo abierto; se guarda como lista de textos (rememberSaveable). */
sealed interface Dialog {
    data object Qr : Dialog

    data class Paste(val text: String) : Dialog

    data class KeyChanged(val url: String) : Dialog

    data class Identity(val id: String, val nick: String, val fingerprint: String) : Dialog

    data class Revoke(val id: String, val nick: String) : Dialog

    data object Purge : Dialog

    data object Ttl : Dialog
}

private val DialogSaver = Saver<Dialog?, List<String>>(
    save = { d ->
        when (d) {
            null -> listOf("")
            Dialog.Qr -> listOf("qr")
            is Dialog.Paste -> listOf("paste", d.text)
            is Dialog.KeyChanged -> listOf("key", d.url)
            is Dialog.Identity -> listOf("identity", d.id, d.nick, d.fingerprint)
            is Dialog.Revoke -> listOf("revoke", d.id, d.nick)
            Dialog.Purge -> listOf("purge")
            Dialog.Ttl -> listOf("ttl")
        }
    },
    restore = { l ->
        when (l[0]) {
            "qr" -> Dialog.Qr
            "paste" -> Dialog.Paste(l[1])
            "key" -> Dialog.KeyChanged(l[1])
            "identity" -> Dialog.Identity(l[1], l[2], l[3])
            "revoke" -> Dialog.Revoke(l[1], l[2])
            "purge" -> Dialog.Purge
            "ttl" -> Dialog.Ttl
            else -> null
        }
    },
)

private fun readAtMost(input: java.io.InputStream, limit: Int): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buf = ByteArray(64 * 1024)
    while (out.size() < limit) {
        val n = input.read(buf, 0, minOf(buf.size, limit - out.size()))
        if (n < 0) break
        out.write(buf, 0, n)
    }
    return out.toByteArray()
}

private fun toast(context: Context, text: String) = Toast.makeText(context, text, Toast.LENGTH_LONG).show()

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun MeshApp() {
    val context = LocalContext.current
    var chatId by rememberSaveable { mutableStateOf<String?>(null) }
    var chatNick by rememberSaveable { mutableStateOf("") }
    var dialog by rememberSaveable(stateSaver = DialogSaver) { mutableStateOf<Dialog?>(null) }
    var draft by rememberSaveable { mutableStateOf("") }
    var ttl by rememberSaveable { mutableStateOf(2) }
    var picking by rememberSaveable { mutableStateOf(false) }
    // Lo que se sabe del servicio: nada verificado sobrevive a la recreación.
    var snapshot by remember { mutableStateOf<Snapshot?>(null) }
    var lost by remember { mutableStateOf(false) }
    var adding by remember { mutableStateOf(false) }

    LifecycleStartEffect(Unit) {
        val link = MeshLink(context.applicationContext, 2_000, { s: IUnboundMesh ->
            Snapshot(s.identityUrl, s.fingerprint, s.listContactsJson(), s.queueStatsJson, s.statusJson)
        }) { value ->
            if (value == null) {
                lost = true
            } else {
                lost = false
                snapshot = value
            }
        }
        link.open()
        onStopOrDispose { link.close() }
    }

    fun add(url: String, asNew: Boolean) {
        if (adding) return
        adding = true
        MeshCalls.call(context, { s -> if (asNew) s.addContactAsNew(url) else s.addContact(url) }) { r ->
            adding = false
            when (r) {
                is MeshCalls.Outcome.Ok -> when (r.value) {
                    IUnboundMesh.ADD_OK -> toast(context, T.ADDED)
                    IUnboundMesh.ADD_ALREADY_KNOWN -> toast(context, T.ADD_KNOWN)
                    IUnboundMesh.ADD_KEY_CHANGED -> dialog = Dialog.KeyChanged(url)
                    IUnboundMesh.ADD_SELF -> toast(context, T.ADD_SELF)
                    else -> toast(context, T.ADD_INVALID)
                }
                else -> toast(context, T.SERVICE_UNAVAILABLE)
            }
        }
    }

    // Registrado siempre: la imagen llega aunque la actividad se recree con el
    // selector delante.
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        picking = false
        if (uri == null) return@rememberLauncherForActivityResult
        Thread {
            val text = runCatching {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    val bytes = readAtMost(input, MAX_IMAGE + 1)
                    if (bytes.size > MAX_IMAGE) null else Qr.decodeImage(bytes)?.let { Qr.decode(it) }
                }
            }.getOrNull()
            android.os.Handler(android.os.Looper.getMainLooper()).post {
                if (text == null) toast(context, T.NO_QR) else add(text, false)
            }
        }.start()
    }

    val id = chatId
    if (id == null) {
        Home(
            snapshot = snapshot,
            lost = lost,
            onShowQr = { if (snapshot != null && dialog == null) dialog = Dialog.Qr },
            onCopy = {
                snapshot?.let { s ->
                    val clip = ClipData.newPlainText(T.MY_CARD, s.url)
                    if (Build.VERSION.SDK_INT >= 33) {
                        clip.description.extras = PersistableBundle().apply {
                            putBoolean("android.content.extra.IS_SENSITIVE", false)
                        }
                    }
                    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
                }
            },
            onPickImage = {
                if (!picking) {
                    picking = true
                    runCatching { picker.launch(arrayOf("image/*")) }.onFailure {
                        picking = false
                        toast(context, T.NO_QR)
                    }
                }
            },
            onPaste = {
                if (dialog == null) {
                    val cm = context.getSystemService(ClipboardManager::class.java)
                    val clip = cm.primaryClip
                    val t = if (clip != null && clip.itemCount > 0) clip.getItemAt(0).text?.toString() else null
                    dialog = Dialog.Paste(if (t != null && t.startsWith(T.CARD_PREFIX)) t else "")
                }
            },
            onOpen = { c ->
                if (dialog == null) {
                    if (c.changed) {
                        dialog = Dialog.Identity(c.id, c.nickname, c.pendingFingerprint)
                    } else {
                        chatId = c.id
                        chatNick = c.nickname
                    }
                }
            },
            onRevoke = { c -> if (dialog == null) dialog = Dialog.Revoke(c.id, c.nickname) },
            onRelay = { on ->
                if (snapshot != null) {
                    MeshCalls.call(context, { s ->
                        s.allowRelay(on, RELAY_QUOTA, System.currentTimeMillis() + RELAY_DURATION)
                    }) {}
                }
            },
            onDiscover = {
                if (snapshot != null) {
                    MeshCalls.call(context, { s ->
                        s.setDiscoveryEnabled(true, System.currentTimeMillis() + DISCOVERY_DURATION)
                    }) {}
                }
            },
            onPurge = { if (snapshot != null && dialog == null) dialog = Dialog.Purge },
        )
    } else {
        BackHandler { chatId = null }
        Chat(
            contactId = id,
            nick = chatNick,
            draft = draft,
            onDraft = { draft = it },
            ttl = ttl,
            onAskTtl = { if (dialog == null) dialog = Dialog.Ttl },
            onSent = { sent -> if (draft == sent) draft = "" },
        )
    }

    val close = { dialog = null }
    when (val d = dialog) {
        null -> {}
        Dialog.Qr -> {
            val s = snapshot ?: return
            val qr = remember(s.url) { Qr.encode(s.url, 720)?.asImageBitmap() }
            AlertDialog(
                onDismissRequest = close,
                modifier = Modifier.semantics { testTagsAsResourceId = true },
                confirmButton = { TextButton(onClick = close, modifier = Modifier.testTag("confirm")) { Text(T.OK) } },
                title = { Text(T.MY_CARD, modifier = Modifier.testTag("dialog-title")) },
                text = {
                    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                        Text(
                            T.fingerprint(T.group(s.fingerprint)),
                            fontFamily = FontFamily.Monospace,
                            modifier = Modifier.testTag("dialog-text"),
                        )
                        if (qr != null) {
                            Image(
                                qr,
                                contentDescription = T.MY_CARD,
                                modifier = Modifier.fillMaxWidth().aspectRatio(1f).testTag("qr"),
                            )
                        }
                    }
                },
            )
        }
        is Dialog.Paste -> AlertDialog(
            onDismissRequest = close,
            modifier = Modifier.semantics { testTagsAsResourceId = true },
            confirmButton = {
                TextButton(
                    onClick = {
                        dialog = null
                        add(d.text.trim(), false)
                    },
                    modifier = Modifier.testTag("confirm"),
                ) { Text(T.OK) }
            },
            dismissButton = { TextButton(onClick = close, modifier = Modifier.testTag("dismiss")) { Text(T.CANCEL) } },
            title = { Text(T.ADD_FROM_TEXT, modifier = Modifier.testTag("dialog-title")) },
            text = {
                OutlinedTextField(
                    value = d.text,
                    onValueChange = { dialog = Dialog.Paste(it) },
                    placeholder = { Text(T.PASTE_HINT) },
                    singleLine = false,
                    modifier = Modifier.fillMaxWidth().testTag("paste-field"),
                )
            },
        )
        is Dialog.KeyChanged -> Confirm(
            text = T.ADD_KEY_CHANGED + "\n\n" + T.ADD_SAME_NAME,
            confirm = T.ADD_AS_NEW,
            onConfirm = {
                dialog = null
                add(d.url, true)
            },
            onDismiss = close,
        )
        is Dialog.Identity -> Confirm(
            title = T.CONFIRM_IDENTITY,
            text = T.confirmIdentityText(d.nick, T.group(d.fingerprint)),
            confirm = T.CONFIRM_IDENTITY,
            onConfirm = {
                dialog = null
                MeshCalls.call(context, { s -> s.confirmIdentityChange(d.id) }) {}
            },
            onDismiss = close,
        )
        is Dialog.Revoke -> Confirm(
            text = T.revokeConfirm(d.nick),
            confirm = T.REVOKE,
            onConfirm = {
                dialog = null
                MeshCalls.call(context, { s -> s.revokePeer(d.id) }) {}
            },
            onDismiss = close,
        )
        Dialog.Purge -> Confirm(
            text = T.PURGE_CONFIRM,
            confirm = T.YES,
            onConfirm = {
                dialog = null
                MeshCalls.call(context, { s -> s.purgeQueue() }) {}
            },
            onDismiss = close,
        )
        Dialog.Ttl -> AlertDialog(
            onDismissRequest = close,
            modifier = Modifier.semantics { testTagsAsResourceId = true },
            confirmButton = { TextButton(onClick = close, modifier = Modifier.testTag("dismiss")) { Text(T.CANCEL) } },
            title = { Text(T.TTL_LABEL, modifier = Modifier.testTag("dialog-title")) },
            text = {
                Column(Modifier.fillMaxWidth().selectableGroup()) {
                    T.TTL_NAMES.forEachIndexed { i, name ->
                        RadioRow("ttl-$i", name, ttl == i) {
                            ttl = i
                            dialog = null
                        }
                    }
                }
            },
        )
    }
}

@Composable
private fun Confirm(text: String, confirm: String, onConfirm: () -> Unit, onDismiss: () -> Unit, title: String? = null) {
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.semantics { testTagsAsResourceId = true },
        confirmButton = { TextButton(onClick = onConfirm, modifier = Modifier.testTag("confirm")) { Text(confirm) } },
        dismissButton = { TextButton(onClick = onDismiss, modifier = Modifier.testTag("dismiss")) { Text(T.CANCEL) } },
        title = title?.let { { Text(it, modifier = Modifier.testTag("dialog-title")) } },
        text = { Text(text, modifier = Modifier.testTag("dialog-text")) },
    )
}

@Composable
private fun RadioRow(tag: String, label: String, selected: Boolean, onClick: () -> Unit) {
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
private fun Section(tag: String, text: String, top: Int) {
    Text(
        text,
        style = MaterialTheme.typography.titleLarge,
        modifier = Modifier.fillMaxWidth().padding(top = top.dp).semantics { heading() }.testTag(tag),
    )
}

@Composable
private fun ButtonPair(a: Pair<String, String>, onA: () -> Unit, b: Pair<String, String>, onB: () -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(onClick = onA, modifier = Modifier.weight(1f).testTag(a.first)) { Text(a.second) }
        Button(onClick = onB, modifier = Modifier.weight(1f).testTag(b.first)) { Text(b.second) }
    }
}

@OptIn(ExperimentalComposeUiApi::class, ExperimentalFoundationApi::class)
@Composable
private fun Home(
    snapshot: Snapshot?,
    lost: Boolean,
    onShowQr: () -> Unit,
    onCopy: () -> Unit,
    onPickImage: () -> Unit,
    onPaste: () -> Unit,
    onOpen: (Contact) -> Unit,
    onRevoke: (Contact) -> Unit,
    onRelay: (Boolean) -> Unit,
    onDiscover: () -> Unit,
    onPurge: () -> Unit,
) {
    val context = LocalContext.current
    val queue = snapshot?.let { Parse.queue(it.queueJson) }
    val status = snapshot?.let { Parse.status(it.statusJson) }
    Column(
        modifier = Modifier
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true }
            .fillMaxSize()
            .padding(16.dp)
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        val line = when {
            lost -> T.SERVICE_UNAVAILABLE
            status != null && !status.permissions -> T.PERMISSIONS_NEEDED
            else -> null
        }
        if (line != null) {
            Text(
                line,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = 8.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite }
                    .testTag("status"),
            )
        }
        Text(
            T.WARNING,
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.fillMaxWidth().padding(bottom = 16.dp).testTag("warning"),
        )
        Section("my-card", T.MY_CARD, 0)
        Text(
            snapshot?.let { T.fingerprint(T.group(it.fingerprint)) } ?: "",
            style = MaterialTheme.typography.bodyMedium,
            fontFamily = FontFamily.Monospace,
            modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp).testTag("fingerprint"),
        )
        ButtonPair("show-qr" to T.SHOW_QR, onShowQr, "copy-card" to T.COPY_CARD, onCopy)
        Section("add-title", T.ADD_CONTACT, 16)
        ButtonPair("add-image" to T.ADD_FROM_IMAGE, onPickImage, "add-text" to T.ADD_FROM_TEXT, onPaste)
        Section("contacts-title", T.CONTACTS, 16)
        Column(Modifier.fillMaxWidth().testTag("contacts")) {
            val contacts = snapshot?.let { Parse.contacts(it.contactsJson) }.orEmpty()
            if (snapshot != null && contacts.isEmpty()) {
                Text(T.NO_CONTACTS, modifier = Modifier.testTag("no-contacts"))
            }
            for (c in contacts) {
                val state = when {
                    c.changed -> T.IDENTITY_CHANGED
                    c.present -> T.PRESENT
                    else -> T.ABSENT
                }
                Text(
                    T.contactLine(c.nickname, state),
                    modifier = Modifier
                        .fillMaxWidth()
                        .combinedClickable(
                            onLongClickLabel = T.REVOKE,
                            onLongClick = { onRevoke(c) },
                            onClick = { onOpen(c) },
                        )
                        .testTag("contact-${c.nickname}")
                        .padding(vertical = 12.dp),
                )
            }
        }
        Row(
            Modifier
                .fillMaxWidth()
                .padding(top = 16.dp)
                .toggleable(value = queue?.relaying == true, role = Role.Switch, onValueChange = onRelay)
                .testTag("relay"),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(T.RELAY_TITLE, modifier = Modifier.weight(1f))
            Switch(checked = queue?.relaying == true, onCheckedChange = null)
        }
        Text(
            T.relayText(Formatter.formatShortFileSize(context, RELAY_QUOTA)),
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.fillMaxWidth().testTag("relay-text"),
        )
        val until = status?.discoveryUntil ?: 0
        val active = status?.discoveryActive == true && until > System.currentTimeMillis()
        Button(
            onClick = onDiscover,
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("discovery"),
        ) {
            Text(if (active) T.discoveryActive(DateFormat.getTimeFormat(context).format(until)) else T.DISCOVERY)
        }
        Text(
            queue?.let { T.queue(it.own, it.relay, Formatter.formatShortFileSize(context, it.bytes)) } ?: "",
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("queue"),
        )
        Button(onClick = onPurge, modifier = Modifier.testTag("purge")) { Text(T.PURGE_QUEUE) }
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
private fun Chat(
    contactId: String,
    nick: String,
    draft: String,
    onDraft: (String) -> Unit,
    ttl: Int,
    onAskTtl: () -> Unit,
    onSent: (String) -> Unit,
) {
    val context = LocalContext.current
    var history by remember(contactId) { mutableStateOf<List<Entry>>(emptyList()) }
    var sending by remember { mutableStateOf(false) }
    LifecycleStartEffect(contactId) {
        val link = MeshLink(context.applicationContext, 3_000, { s: IUnboundMesh ->
            s.getConversationJson(contactId)
        }) { json -> if (json != null) history = Parse.history(json) }
        link.open()
        onStopOrDispose { link.close() }
    }
    val time = DateFormat.getTimeFormat(context)
    val list = rememberLazyListState()
    LaunchedEffect(history.size) {
        if (history.isNotEmpty()) list.scrollToItem(history.lastIndex)
    }

    fun send() {
        val text = draft.trim()
        if (text.isEmpty() || sending) return
        val body = text.toByteArray(StandardCharsets.UTF_8)
        if (body.size > IUnboundMesh.MAX_BODY_BYTES) {
            toast(context, T.TOO_LONG)
            return
        }
        val sent = draft
        sending = true
        MeshCalls.call(context, { s -> s.sendLocal(contactId, body, T.TTL_MILLIS[ttl]) }) { r ->
            sending = false
            when (r) {
                is MeshCalls.Outcome.Ok -> onSent(sent)
                is MeshCalls.Outcome.Failed -> {
                    val e = r.error
                    val reason = if (e is IllegalArgumentException) {
                        "INVALID_ARGUMENT"
                    } else {
                        e.message.orEmpty().substringBefore(':').ifEmpty { "STORAGE" }
                    }
                    toast(context, T.sendError(reason))
                }
                MeshCalls.Outcome.Unavailable -> toast(context, T.SERVICE_UNAVAILABLE)
            }
        }
    }

    Column(
        modifier = Modifier
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true }
            .fillMaxSize()
            .padding(8.dp),
    ) {
        Text(
            nick,
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.fillMaxWidth().padding(8.dp).semantics { heading() }.testTag("nick"),
        )
        LazyColumn(state = list, modifier = Modifier.fillMaxWidth().weight(1f).testTag("messages")) {
            items(history, key = { it.id }) { e ->
                val at = time.format(e.at)
                Text(
                    if (e.out) "$at · Tú: ${e.text}\n    ${T.stateLabel(e.state)}" else "$at · $nick: ${e.text}",
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 12.dp).testTag("message"),
                )
            }
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(T.TTL_LABEL, modifier = Modifier.padding(horizontal = 8.dp))
            TextButton(onClick = onAskTtl, modifier = Modifier.testTag("ttl")) { Text(T.TTL_NAMES[ttl]) }
        }
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = onDraft,
                placeholder = { Text(T.MESSAGE_HINT) },
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.Sentences,
                    autoCorrectEnabled = false,
                ),
                singleLine = false,
                maxLines = 4,
                modifier = Modifier.weight(1f).testTag("input"),
            )
            Button(onClick = { send() }, modifier = Modifier.testTag("send")) { Text(T.SEND) }
        }
    }
}
