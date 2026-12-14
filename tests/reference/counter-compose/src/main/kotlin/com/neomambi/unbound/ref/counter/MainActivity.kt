package com.neomambi.unbound.ref.counter

import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/** Variante A de UI-1: misma pantalla que rust/apps/counter. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Surface(color = MaterialTheme.colorScheme.surface) {
                    CounterScreen()
                }
            }
        }
    }
}

/** Latido sin estado leído: no recompone ni dibuja (como el de la variante B). */
private class Beats {
    var count = 0L
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun CounterScreen() {
    var count by rememberSaveable { mutableIntStateOf(0) }
    val beats = remember { Beats() }
    LaunchedEffect(Unit) {
        while (true) {
            delay(500)
            beats.count++
            if (Log.isLoggable("UnboundRef", Log.DEBUG)) {
                Log.d("UnboundRef", "latido ${beats.count}")
            }
        }
    }
    Column(
        modifier = Modifier
            .safeDrawingPadding()
            .semantics { testTagsAsResourceId = true }
            .fillMaxSize()
            .padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            "Contador",
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier.semantics { heading() }.testTag("title"),
        )
        Text(
            "$count",
            style = MaterialTheme.typography.headlineSmall,
            // Relleno antes de la semántica: los límites accesibles son los del
            // texto, como en unbound-ui (semántica al final de la cadena).
            modifier = Modifier
                .padding(vertical = 16.dp)
                .testTag("count")
                .semantics {
                    contentDescription = "Valor: $count"
                    liveRegion = LiveRegionMode.Polite
                },
        )
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Button(onClick = { count++ }, modifier = Modifier.testTag("add")) { Text("Sumar") }
            Button(onClick = { count = 0 }, enabled = count > 0, modifier = Modifier.testTag("reset")) {
                Text("Reiniciar")
            }
        }
    }
}
