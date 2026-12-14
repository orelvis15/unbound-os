package com.neomambi.unbound.ref.launcher

import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.LauncherApps
import android.graphics.drawable.Drawable
import android.os.Bundle
import android.os.UserManager
import android.provider.Settings
import android.util.LruCache
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.util.Consumer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Referencia de APP-5 (lanzador opcional): la misma pantalla que
 * rust/apps/launcher, con el orden y la búsqueda de Launcher3 (sus clases sin
 * cambios). Búsqueda arriba; favoritas y todas las apps en una LazyColumn;
 * pulsación larga para fijar o quitar una favorita; Intro abre el primer
 * resultado; «atrás» con búsqueda la vacía; Inicio la vacía, quita el foco y
 * vuelve arriba.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Surface(color = MaterialTheme.colorScheme.surface, modifier = Modifier.fillMaxSize()) {
                    LauncherApp(this)
                }
            }
        }
    }
}

private const val SEARCH_HINT = "Buscar apps"
private const val ALL_APPS = "Todas las apps"
private const val NOT_INSTALLED = "No se instaló la aplicación."
private const val FAVORITES = "Favoritas"
private const val ADD_FAVORITE = "Añadir a favoritas"
private const val REMOVE_FAVORITE = "Quitar de favoritas"
private const val CHOOSE_LAUNCHER = "Elegir otro lanzador"

private val icons = LruCache<String, Drawable.ConstantState>(256)

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun LauncherApp(activity: ComponentActivity) {
    val context = LocalContext.current
    var apps by remember { mutableStateOf<List<LauncherApp>?>(null) }
    var favorites by remember { mutableStateOf<List<String>?>(null) }
    var query by rememberSaveable { mutableStateOf("") }
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current

    DisposableEffect(Unit) {
        val repo = AppsRepository(context.applicationContext) { apps = it }
        repo.start()
        onDispose { repo.stop() }
    }
    LaunchedEffect(Unit) {
        favorites = withContext(Dispatchers.IO) { Favorites.read(context.filesDir) }
    }

    fun reset() {
        query = ""
        focus.clearFocus()
        keyboard?.hide()
        scope.launch { listState.scrollToItem(0) }
    }
    DisposableEffect(activity) {
        val listener = Consumer<Intent> { intent ->
            if (intent.hasCategory(Intent.CATEGORY_HOME)) reset()
        }
        activity.addOnNewIntentListener(listener)
        onDispose { activity.removeOnNewIntentListener(listener) }
    }
    BackHandler(enabled = query.isNotEmpty()) { reset() }

    fun open(app: LauncherApp) {
        if (!app.enabled) return
        try {
            context.getSystemService(LauncherApps::class.java).startMainActivity(app.component, app.user, null, null)
        } catch (e: ActivityNotFoundException) {
            Toast.makeText(context, NOT_INSTALLED, Toast.LENGTH_SHORT).show()
        } catch (e: SecurityException) {
            Toast.makeText(context, NOT_INSTALLED, Toast.LENGTH_SHORT).show()
        }
    }

    fun toggle(app: LauncherApp) {
        val favs = favorites ?: return
        val next = if (app.key in favs) favs - app.key else favs + app.key
        favorites = next
        scope.launch(Dispatchers.IO) { Favorites.write(context.filesDir, next) }
    }

    val list = apps
    val favs = favorites
    val results = remember(list, query) { if (list == null || query.isEmpty()) emptyList() else searchApps(list, query) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true },
    ) {
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .testTag("search"),
            placeholder = { Text(SEARCH_HINT) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Words,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Text,
                imeAction = ImeAction.Search,
            ),
            keyboardActions = KeyboardActions(onSearch = { results.firstOrNull()?.let { open(it) } }),
        )
        if (list == null || favs == null) return@Column
        LazyColumn(
            state = listState,
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .testTag("apps"),
        ) {
            if (query.isEmpty()) {
                val pinned = favs.mapNotNull { k -> list.firstOrNull { it.key == k } }
                if (pinned.isNotEmpty()) {
                    item(key = "favorites-header") { Header("favorites-header", FAVORITES) }
                    items(pinned, key = { "fav:" + it.key }) { AppRow(it, true, "fav-", ::open, ::toggle) }
                }
                item(key = "all-header") { Header("all-header", ALL_APPS) }
                items(list, key = { "app:" + it.key }) { AppRow(it, it.key in favs, "app-", ::open, ::toggle) }
                item(key = "footer") {
                    TextButton(
                        onClick = {
                            try {
                                context.startActivity(Intent(Settings.ACTION_HOME_SETTINGS))
                            } catch (e: ActivityNotFoundException) {
                                // Sin pantalla de elección: nada que abrir.
                            }
                        },
                        modifier = Modifier
                            .padding(horizontal = 8.dp, vertical = 8.dp)
                            .testTag("choose-launcher"),
                    ) { Text(CHOOSE_LAUNCHER) }
                }
            } else if (results.isEmpty()) {
                item(key = "no-results") {
                    Text(
                        "No hay apps que coincidan con \"$query\"",
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(16.dp)
                            .testTag("no-results"),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            } else {
                // Claves propias de los resultados: al empezar o vaciar la
                // búsqueda no se busca la fila que estaba arriba y la lista
                // vuelve al principio (Launcher3 los muestra en otra lista).
                items(results, key = { "res:" + it.key }) { AppRow(it, it.key in favs, "app-", ::open, ::toggle) }
            }
        }
    }
}

@Composable
private fun Header(tag: String, text: String) {
    Text(
        text,
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, top = 16.dp, end = 16.dp, bottom = 8.dp)
            .semantics { heading() }
            .testTag(tag),
        style = MaterialTheme.typography.titleMedium,
        color = MaterialTheme.colorScheme.primary,
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun AppRow(
    app: LauncherApp,
    favorite: Boolean,
    prefix: String,
    open: (LauncherApp) -> Unit,
    toggle: (LauncherApp) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(64.dp)
            .combinedClickable(
                enabled = app.enabled,
                onLongClickLabel = if (favorite) REMOVE_FAVORITE else ADD_FAVORITE,
                onLongClick = { toggle(app) },
                onClick = { open(app) },
            )
            // Lo que anuncia Launcher3: «Work Camera», «Se inhabilitó …».
            .then(app.description?.let { d -> Modifier.semantics { contentDescription = d } } ?: Modifier)
            .padding(horizontal = 16.dp)
            .testTag(prefix + app.key),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AppIcon(app, Modifier.size(48.dp))
        Text(
            app.label,
            modifier = Modifier
                .weight(1f)
                .padding(start = 16.dp),
            style = MaterialTheme.typography.bodyLarge,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Icono de LauncherActivityInfo.getBadgedIcon(0), cargado fuera del hilo principal. */
@Composable
private fun AppIcon(app: LauncherApp, modifier: Modifier) {
    val context = LocalContext.current
    val drawable by produceState(icons.get(app.key)?.newDrawable(context.resources), app.key) {
        if (value == null) {
            val d = withContext(Dispatchers.IO) {
                val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setComponent(app.component)
                context.getSystemService(LauncherApps::class.java).resolveActivity(intent, app.user)?.getBadgedIcon(0)
            }
            d?.constantState?.let { icons.put(app.key, it) }
            value = d
        }
    }
    val d = drawable
    if (d != null) {
        Image(painter = remember(d) { DrawablePainter(d) }, contentDescription = null, modifier = modifier)
    } else {
        Box(modifier)
    }
}
