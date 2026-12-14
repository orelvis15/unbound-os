// Oráculo de paridad de las listas perezosas (LazyColumn) de unbound-ui-layout.
//
// Lee las secuencias de `tests/lazy/fixtures/*.json`: una LazyColumn con su
// estado, sus datos y una serie de pasos (scrollBy, scrollToItem,
// requestScrollToItem, cambio de datos, cambio de restricciones y la acción
// de accesibilidad scrollToIndex). Ejecuta cada paso con Compose
// Multiplatform 1.13.0 en un ImageComposeScene, renderiza hasta que Compose
// deja de medir (ver `settle`) y guarda en `tests/lazy/goldens/` lo que se
// observa después:
//
// - LazyListState: firstVisibleItemIndex/Offset, canScrollForward/Backward,
//   el valor devuelto por scrollBy y numMeasurePasses (diagnóstico);
// - layoutInfo: visibleItemsInfo (índice, offset, tamaño), totalItemsCount,
//   viewportStart/EndOffset, rellenos, espacio y tamaño de la ventana;
// - la posición y el tamaño reales de cada elemento visible, medidos con sus
//   coordenadas respecto a las de la lista;
// - la semántica del nodo de la lista: CollectionInfo, VerticalScrollAxisRange
//   y GetScrollViewportLength.
//
// Si Compose lanza una excepción, se guarda su clase y su mensaje y la
// secuencia se detiene en ese paso.
package unbound.layout.oracle

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.ScrollableDefaults
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyList
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.rememberOverscrollEffect
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.requireLayoutCoordinates
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import java.io.File
import java.util.Collections
import java.util.IdentityHashMap
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Un elemento de los datos: clave, ancho (-1 = todo el ancho) y alto en px. */
data class LazyItem(val key: Long, val width: Int, val height: Int)

fun parseItems(e: JsonElement): List<LazyItem> =
    e.jsonArray.map {
        val a = it.jsonArray
        LazyItem(a[0].jsonPrimitive.content.toLong(), a[1].jsonPrimitive.content.toInt(), a[2].jsonPrimitive.content.toInt())
    }

// --- Sondas ------------------------------------------------------------------------

/**
 * Nodo de modificador que se registra mientras está adjunto, para leer sus
 * coordenadas tras cada fotograma sin depender de cuándo se llaman los
 * callbacks de posición.
 */
class ProbeNode(var key: Long, val probes: MutableSet<ProbeNode>) : Modifier.Node() {
    override fun onAttach() {
        probes.add(this)
    }

    override fun onDetach() {
        probes.remove(this)
    }

    fun coordinates(): LayoutCoordinates = requireLayoutCoordinates()
}

data class ProbeElement(val key: Long, val probes: MutableSet<ProbeNode>) :
    ModifierNodeElement<ProbeNode>() {
    override fun create() = ProbeNode(key, probes)

    override fun update(node: ProbeNode) {
        node.key = key
    }

    // Igualdad por identidad del conjunto, no por contenido.
    override fun equals(other: Any?) = other is ProbeElement && other.key == key && other.probes === probes

    override fun hashCode() = key.hashCode() * 31 + System.identityHashCode(probes)
}

/** Hoja de prueba: mide `constraints.constrain(w, h)`; w = -1 ocupa el ancho máximo. */
@Composable
fun LazyLeaf(item: LazyItem, probes: MutableSet<ProbeNode>) {
    Layout(modifier = ProbeElement(item.key, probes)) { _, c ->
        val w = if (item.width < 0) c.maxWidth else c.constrainWidth(item.width)
        layout(w, c.constrainHeight(item.height)) {}
    }
}

// --- Ejecución ---------------------------------------------------------------------

/** Lee LazyListState.numMeasurePasses (interno) por reflexión. */
fun measurePasses(state: LazyListState): Int =
    LazyListState::class.java.methods.first { it.name.startsWith("getNumMeasurePasses") }.invoke(state) as Int

fun findTagged(node: SemanticsNode, tag: String): SemanticsNode? {
    if (node.config.getOrNull(SemanticsProperties.TestTag) == tag) return node
    for (child in node.children) findTagged(child, tag)?.let { return it }
    return null
}

fun j(v: Int) = JsonPrimitive(v)

fun j(v: Boolean) = JsonPrimitive(v)

/** Floats como texto (`Float.toString`), que se relee exacto en Rust. */
fun jf(v: Float) = JsonPrimitive(v.toString())

fun ints(vararg v: Int) = JsonArray(v.map { JsonPrimitive(it) })

@OptIn(ExperimentalComposeUiApi::class, ExperimentalFoundationApi::class)
fun runLazyFixture(fx: JsonObject): JsonObject {
    val name = fx.str("name")!!
    val density = Density(parseFloat(fx["density"]), 1f)
    val direction = if (fx.str("layoutDirection") == "Rtl") LayoutDirection.Rtl else LayoutDirection.Ltr
    val pad = fx["padding"]!!.jsonArray.map { Dp(parseFloat(it)) }
    val spacing = fx["spacing"]?.let { if (it is JsonPrimitive && it.content == "null") null else Dp(parseFloat(it)) }
    val align = fx["align"]?.let(::parseHorizontal) ?: androidx.compose.ui.Alignment.Start
    val useKeys = fx.bool("keys", true)
    val beyondBounds = fx.int("beyondBounds") ?: 0
    val initial = fx["initial"]!!.jsonArray.map { it.jsonPrimitive.content.toInt() }
    val itemsState = mutableStateOf(parseItems(fx["items"]!!))
    val constraintsState =
        mutableStateOf(fx["constraints"]!!.jsonArray.map(::parseConstraint).let { Constraints(it[0], it[1], it[2], it[3]) })
    val state = LazyListState(initial[0], initial[1])
    val itemProbes: MutableSet<ProbeNode> = Collections.newSetFromMap(IdentityHashMap())
    val listProbes: MutableSet<ProbeNode> = Collections.newSetFromMap(IdentityHashMap())
    val frames = ArrayList<JsonElement>()
    val out = LinkedHashMap<String, JsonElement>()
    out["name"] = JsonPrimitive(name)
    var scene: ImageComposeScene? = null
    var stepName = "init"
    var lastPasses = 0

    fun record(op: String, consumed: Float?) {
        val info = state.layoutInfo
        val list = itemsState.value
        val f = LinkedHashMap<String, JsonElement>()
        f["op"] = JsonPrimitive(op)
        consumed?.let { f["consumed"] = jf(it) }
        f["first"] = ints(state.firstVisibleItemIndex, state.firstVisibleItemScrollOffset)
        f["fwd"] = j(state.canScrollForward)
        f["back"] = j(state.canScrollBackward)
        f["size"] = ints(info.viewportSize.width, info.viewportSize.height)
        f["total"] = j(info.totalItemsCount)
        f["viewport"] = ints(info.viewportStartOffset, info.viewportEndOffset)
        f["padding"] = ints(info.beforeContentPadding, info.afterContentPadding)
        f["spacing"] = j(info.mainAxisItemSpacing)
        val listProbe = listProbes.singleOrNull() ?: error("$name: sonda de la lista ausente")
        val listCoords = listProbe.coordinates()
        check(listCoords.size.width == info.viewportSize.width && listCoords.size.height == info.viewportSize.height) {
            "$name: tamaño de la lista ${listCoords.size} y viewportSize ${info.viewportSize}"
        }
        val attached = itemProbes.filter { it.isAttached }
        val visible = ArrayList<JsonElement>()
        val placed = ArrayList<JsonElement>()
        for (item in info.visibleItemsInfo) {
            val dataKey = list[item.index].key
            if (useKeys) check(item.key == dataKey) { "$name: clave ${item.key} != $dataKey" }
            visible.add(ints(item.index, item.offset, item.size).let { JsonArray(listOf(it[0], JsonPrimitive(dataKey), it[1], it[2])) })
            val probe = attached.filter { it.key == dataKey }.singleOrNull() ?: error("$name: sonda de $dataKey ausente o repetida")
            val c = probe.coordinates()
            val p = listCoords.localPositionOf(c, Offset.Zero)
            check(p.x == Math.round(p.x).toFloat() && p.y == Math.round(p.y).toFloat()) { "$name: posición no entera $p" }
            placed.add(ints(Math.round(p.x), Math.round(p.y), c.size.width, c.size.height))
        }
        f["visible"] = JsonArray(visible)
        f["placed"] = JsonArray(placed)
        val root = scene!!.semanticsOwners.firstNotNullOfOrNull { findTagged(it.unmergedRootSemanticsNode, "list") }
            ?: error("$name: nodo semántico de la lista ausente")
        val config = root.config
        val ci = config[SemanticsProperties.CollectionInfo]
        val range = config[SemanticsProperties.VerticalScrollAxisRange]
        val lengths = ArrayList<Float>()
        val gotLength = config[SemanticsActions.GetScrollViewportLength].action!!.invoke(lengths)
        check(gotLength && lengths.size == 1) { "$name: getScrollViewportLength" }
        check(config.getOrNull(SemanticsProperties.IsTraversalGroup) == true) { "$name: isTraversalGroup" }
        f["semantics"] =
            JsonArray(
                listOf(
                    j(ci.rowCount),
                    j(ci.columnCount),
                    jf(range.value()),
                    jf(range.maxValue()),
                    j(range.reverseScrolling),
                    jf(lengths[0]),
                )
            )
        val passes = measurePasses(state)
        f["passes"] = j(passes - lastPasses)
        lastPasses = passes
        frames.add(JsonObject(f))
    }

    // Una medida que mueve la ventana de claves (nearestRange) escribe un
    // estado que la propia medida leyó, y esa escritura vuelve a invalidarla.
    // Cuándo llega la invalidación depende de cuándo entrega el anfitrión las
    // notificaciones de escritura: en el mismo fotograma, en el siguiente o
    // nunca, si llega mientras la lista aún se mide. Se renderiza hasta que la
    // lista deja de medirse, para guardar el estado al que converge Compose.
    fun settle() {
        scene!!.render()
        repeat(8) {
            val before = measurePasses(state)
            scene!!.render()
            if (measurePasses(state) == before) return
        }
        error("$name: Compose no deja de medir")
    }

    try {
        scene =
            ImageComposeScene(width = 64, height = 64, density = density, layoutDirection = direction) {
                CompositionLocalProvider(LocalDensity provides density, LocalLayoutDirection provides direction) {
                    val constraints = constraintsState.value
                    Layout(
                        content = {
                            val list = itemsState.value
                            val modifier = Modifier.then(ProbeElement(-1, listProbes)).testTag("list")
                            val padding = PaddingValues(start = pad[0], top = pad[1], end = pad[2], bottom = pad[3])
                            val arrangement = if (spacing == null) Arrangement.Top else Arrangement.spacedBy(spacing)
                            val keyFn: ((Int) -> Any)? = if (useKeys) { i -> list[i].key } else null
                            if (beyondBounds == 0) {
                                LazyColumn(
                                    modifier = modifier,
                                    state = state,
                                    contentPadding = padding,
                                    verticalArrangement = arrangement,
                                    horizontalAlignment = align,
                                ) {
                                    items(list.size, key = keyFn) { i -> LazyLeaf(list[i], itemProbes) }
                                }
                            } else {
                                // El LazyList interno, el único que acepta beyondBoundsItemCount.
                                LazyList(
                                    modifier = modifier,
                                    state = state,
                                    contentPadding = padding,
                                    reverseLayout = false,
                                    isVertical = true,
                                    flingBehavior = ScrollableDefaults.flingBehavior(),
                                    userScrollEnabled = true,
                                    overscrollEffect = rememberOverscrollEffect(),
                                    beyondBoundsItemCount = beyondBounds,
                                    horizontalAlignment = align,
                                    verticalArrangement = arrangement,
                                ) {
                                    items(list.size, key = keyFn) { i -> LazyLeaf(list[i], itemProbes) }
                                }
                            }
                        }
                    ) { measurables, incoming ->
                        val placeable = measurables.first().measure(constraints)
                        layout(incoming.maxWidth, incoming.maxHeight) { placeable.place(0, 0) }
                    }
                }
            }
        settle()
        lastPasses = 0
        record("init", null)
        for ((i, s) in fx["steps"]!!.jsonArray.withIndex()) {
            val step = s.jsonObject
            val op = step.str("op")!!
            stepName = "$i:$op"
            var consumed: Float? = null
            when (op) {
                "scrollBy" -> {
                    val delta = parseFloat(step["delta"])
                    consumed = runBlocking { state.scrollBy(delta) }
                }
                "scrollToItem" -> runBlocking { state.scrollToItem(step.int("index")!!, step.int("offset") ?: 0) }
                "requestScrollToItem" -> state.requestScrollToItem(step.int("index")!!, step.int("offset") ?: 0)
                "items" -> itemsState.value = parseItems(step["items"]!!)
                "constraints" ->
                    constraintsState.value =
                        step["constraints"]!!.jsonArray.map(::parseConstraint).let { Constraints(it[0], it[1], it[2], it[3]) }
                "a11yScrollToIndex" -> {
                    val root =
                        scene.semanticsOwners.firstNotNullOfOrNull { findTagged(it.unmergedRootSemanticsNode, "list") }!!
                    root.config[SemanticsActions.ScrollToIndex].action!!.invoke(step.int("index")!!)
                }
                else -> error("paso desconocido: $op")
            }
            settle()
            record(op, consumed)
        }
    } catch (t: Throwable) {
        if (t is IllegalStateException && t.message?.startsWith("$name:") == true) throw t
        out["error"] = JsonPrimitive("${t::class.simpleName}: ${t.message?.lineSequence()?.first()}")
        out["errorStep"] = JsonPrimitive(stepName)
    } finally {
        try {
            scene?.close()
        } catch (_: Throwable) {}
    }
    out["frames"] = JsonArray(frames)
    return JsonObject(out)
}

fun main(args: Array<String>) {
    require(args.size == 2) { "uso: lazy-oracle <dir de fixtures> <dir de goldens>" }
    val fixturesDir = File(args[0])
    val goldensDir = File(args[1]).apply { mkdirs() }
    val files = fixturesDir.listFiles { f -> f.extension == "json" }!!.sortedBy { it.name }
    var total = 0
    var steps = 0
    var errors = 0
    for (file in files) {
        val doc = Json.parseToJsonElement(file.readText()).jsonObject
        val results = doc["fixtures"]!!.jsonArray.map { runLazyFixture(it.jsonObject) }
        total += results.size
        steps += results.sumOf { it["frames"]!!.jsonArray.size }
        errors += results.count { it.containsKey("error") }
        val text = buildString {
            append("{\n")
            append("  \"composeMultiplatform\": \"$COMPOSE_MULTIPLATFORM\",\n")
            append("  \"jetpackCompose\": \"1.13.1 (foundation idéntico a 1.13.0)\",\n")
            append("  \"results\": [\n")
            results.forEachIndexed { i, r ->
                append("    ")
                append(r.toString())
                if (i < results.size - 1) append(",")
                append("\n")
            }
            append("  ]\n}\n")
        }
        File(goldensDir, file.name).writeText(text)
        println("${file.name}: ${results.size} secuencias")
    }
    println("total: $total secuencias, $steps fotogramas, $errors con excepción de Compose")
}
