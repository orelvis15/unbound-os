package com.neomambi.unbound.ref.appearance

import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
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
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Variante A de APP-2: misma pantalla que rust/apps/appearance. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val store = PrefsStore(filesDir)
        setContent { AppearanceApp(this, store) }
    }
}

private val PrefsSaver = Saver<Prefs?, ByteArray>(
    save = { it?.encode() },
    restore = { Prefs.decode(it) },
)

/**
 * Escala de texto de la app sobre la del sistema sin perder la escala no
 * lineal de Android 14 (`Density(context)` convierte sp con FontScaleConverter):
 * se multiplica el resultado de la conversión del sistema, igual que el
 * anfitrión de unbound-ui con TypedValue.applyDimension(SP) × escala.
 */
private class ScaledText(private val base: Density, private val k: Float) : Density {
    override val density: Float get() = base.density
    override val fontScale: Float get() = base.fontScale * k
    override fun TextUnit.toDp(): Dp = with(base) { this@toDp.toDp() } * k
    override fun Dp.toSp(): TextUnit = with(base) { (this@toSp / k).toSp() }
}

@Composable
fun AppearanceApp(activity: ComponentActivity, store: PrefsStore) {
    val systemLang = Prefs.langFromLocale(LocalConfiguration.current.locales[0].language)
    // Tras una rotación vuelve del estado guardado; tras la muerte del proceso, del archivo.
    var prefs by rememberSaveable(stateSaver = PrefsSaver) { mutableStateOf(null) }
    var saveFailed by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) {
        if (prefs == null) {
            prefs = withContext(Dispatchers.IO) { store.read() } ?: Prefs(lang = systemLang)
        }
    }
    // Hasta leer las preferencias no se pinta nada (sin parpadeo de otro tema).
    val p = prefs ?: return
    val dark = when (p.theme) {
        Prefs.THEME_LIGHT -> false
        Prefs.THEME_DARK -> true
        else -> isSystemInDarkTheme()
    }
    DisposableEffect(dark) {
        activity.enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark },
            navigationBarStyle = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark },
        )
        onDispose {}
    }
    val change: (Prefs) -> Unit = { next ->
        if (next != prefs) {
            prefs = next
            val version = store.nextVersion()
            scope.launch {
                val ok = withContext(Dispatchers.IO) { store.write(next, version) }
                if (ok != null) saveFailed = !ok
            }
        }
    }
    CompositionLocalProvider(
        LocalLayoutDirection provides if (p.lang == Prefs.LANG_AR) LayoutDirection.Rtl else LayoutDirection.Ltr,
        LocalDensity provides ScaledText(LocalDensity.current, p.textScale),
    ) {
        MaterialTheme(colorScheme = if (dark) darkColorScheme() else lightColorScheme()) {
            Surface(color = MaterialTheme.colorScheme.surface, modifier = Modifier.fillMaxSize()) {
                AppearanceScreen(p, saveFailed, change)
            }
        }
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun AppearanceScreen(p: Prefs, saveFailed: Boolean, change: (Prefs) -> Unit) {
    val s = strings(p.lang)
    Column(
        modifier = Modifier
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true }
            .fillMaxSize()
            .padding(24.dp)
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            s.title,
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier.semantics { heading() }.testTag("title"),
        )
        Section(s.theme)
        Group("theme-group") {
            Option("theme-system", s.themeSystem, p.theme == Prefs.THEME_SYSTEM) { change(p.copy(theme = Prefs.THEME_SYSTEM)) }
            Option("theme-light", s.themeLight, p.theme == Prefs.THEME_LIGHT) { change(p.copy(theme = Prefs.THEME_LIGHT)) }
            Option("theme-dark", s.themeDark, p.theme == Prefs.THEME_DARK) { change(p.copy(theme = Prefs.THEME_DARK)) }
        }
        Section(s.size)
        Group("size-group") {
            Option("size-normal", s.sizeNormal, p.size == Prefs.SIZE_NORMAL) { change(p.copy(size = Prefs.SIZE_NORMAL)) }
            Option("size-large", s.sizeLarge, p.size == Prefs.SIZE_LARGE) { change(p.copy(size = Prefs.SIZE_LARGE)) }
            Option("size-larger", s.sizeLarger, p.size == Prefs.SIZE_LARGER) { change(p.copy(size = Prefs.SIZE_LARGER)) }
        }
        Section(s.language)
        Group("lang-group") {
            for ((lang, name) in LANGUAGE_NAMES) {
                val tag = when (lang) {
                    Prefs.LANG_EN -> "lang-en"
                    Prefs.LANG_AR -> "lang-ar"
                    else -> "lang-es"
                }
                Option(tag, name, p.lang == lang) { change(p.copy(lang = lang)) }
            }
        }
        Section(s.preview)
        Text(s.previewText, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.testTag("preview"))
        if (saveFailed) {
            Text(
                s.saveError,
                style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier.testTag("save-error").semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

@Composable
private fun Section(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleLarge,
        modifier = Modifier.padding(top = 16.dp, bottom = 4.dp).semantics { heading() },
    )
}

@Composable
private fun Group(tag: String, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().selectableGroup().testTag(tag)) { content() }
}

/** RadioGroupSample de Material 3: toda la fila es la opción. */
@Composable
private fun Option(tag: String, label: String, selected: Boolean, onClick: () -> Unit) {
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
