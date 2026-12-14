package com.neomambi.unbound.ref.chat

import android.os.Bundle
import android.util.AtomicFile
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import java.io.File
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * Referencia de APP-4 (redacción y entrega de mensajes): la misma pantalla
 * que rust/apps/chat. El borrador es un OutlinedTextField con
 * rememberSaveable; los mensajes viven en files/chat.bin (AtomicFile, solo la
 * última escritura pedida) y un único efecto espera el recibo más próximo.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val file = File(filesDir, "chat.bin")
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Surface(color = MaterialTheme.colorScheme.surface, modifier = Modifier.fillMaxSize()) {
                    ChatApp(file)
                }
            }
        }
    }
}

private val fileLock = Mutex()

private suspend fun readOutbox(file: File): Outbox? = fileLock.withLock {
    withContext(Dispatchers.IO) {
        if (!file.exists()) null else runCatching { Outbox.decode(AtomicFile(file).readFully()) }.getOrNull()
    }
}

/** Solo la última escritura pedida llega al disco. */
private class Saver(private val file: File) {
    private val latest = AtomicLong()

    suspend fun save(bytes: ByteArray) {
        val version = latest.incrementAndGet()
        fileLock.withLock {
            if (latest.get() != version) return
            withContext(Dispatchers.IO) {
                val f = AtomicFile(file)
                val out = f.startWrite()
                try {
                    out.write(bytes)
                    f.finishWrite(out)
                } catch (e: java.io.IOException) {
                    f.failWrite(out)
                }
            }
        }
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun ChatApp(file: File) {
    var draft by rememberSaveable { mutableStateOf("") }
    var outbox by remember { mutableStateOf<Outbox?>(null) }
    val scope = rememberCoroutineScope()
    val saver = remember { Saver(file) }

    LaunchedEffect(Unit) {
        val loaded = readOutbox(file) ?: Outbox()
        if (outbox == null) outbox = loaded
    }

    fun commit(o: Outbox) {
        outbox = o
        val bytes = o.encode()
        scope.launch { saver.save(bytes) }
    }

    // Transporte: espera el recibo pendiente más próximo.
    val due = outbox?.nextDue()
    LaunchedEffect(due) {
        if (due == null) return@LaunchedEffect
        delay(maxOf(0L, due.atMs - System.currentTimeMillis()))
        outbox?.receipt(due.id, due.index)?.let { commit(it) }
    }

    val canSend = outbox != null && draft.isNotBlank()
    fun send() {
        val o = outbox ?: return
        if (draft.isBlank()) return
        val text = draft
        draft = ""
        commit(o.send(text, System.currentTimeMillis()))
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true },
    ) {
        Text(
            "Conversación",
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .semantics { heading() }
                .testTag("title"),
        )
        LazyColumn(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .testTag("messages"),
        ) {
            items(outbox?.messages.orEmpty(), key = { it.id }) { m -> MessageRow(m) }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = { draft = it },
                modifier = Modifier
                    .weight(1f)
                    .testTag("draft"),
                placeholder = { Text("Mensaje") },
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.Sentences,
                    autoCorrectEnabled = true,
                    keyboardType = KeyboardType.Text,
                    imeAction = ImeAction.Send,
                ),
                keyboardActions = KeyboardActions(onSend = { send() }),
                singleLine = false,
                maxLines = 4,
            )
            Button(onClick = { send() }, enabled = canSend, modifier = Modifier.testTag("send")) {
                Text("Enviar")
            }
        }
    }
}

@Composable
fun MessageRow(m: Message) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .testTag("msg-${m.id}"),
    ) {
        Text(m.text, style = MaterialTheme.typography.bodyLarge)
        Text(
            m.state.label,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.testTag("state-${m.id}"),
        )
    }
}
