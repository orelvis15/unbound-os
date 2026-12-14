// Oráculo de paridad de unbound-ui-layout.
//
// Lee los árboles de `tests/fixtures/*.json`, los compone con Box/Row/Column y
// los modificadores de Compose uno a uno, los mide y coloca en un
// ImageComposeScene con las restricciones, la densidad y la dirección de cada
// caso, y escribe en `tests/goldens/` los límites de cada nodo:
//
// - outer: `onGloballyPositioned` el primero de la cadena;
// - inner: `onGloballyPositioned` el último;
// - viewport: `onGloballyPositioned` justo antes del último verticalScroll o
//   horizontalScroll.
//
// Los límites son `positionInRoot()` + `size` (no `boundsInRoot()`, que
// devuelve Rect.Zero para nodos de ancho o alto 0). Si Compose lanza una
// excepción, se guarda su clase y su mensaje.
package unbound.layout.oracle

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.foundation.layout.requiredSizeIn
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAbsoluteAlignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.AlignmentLine
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.LastBaseline
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Versiones fijadas; se escriben en cada golden. */
const val COMPOSE_MULTIPLATFORM = "1.13.0"
const val JETPACK_COMPOSE = "1.13.1 (foundation-layout idéntico a 1.13.0)"

/** Límites registrados por clave: [x, y, ancho, alto]. */
class Record {
    val outer = HashMap<Long, IntArray>()
    val inner = HashMap<Long, IntArray>()
    val viewport = HashMap<Long, IntArray>()
    var nonInteger: String? = null

    fun rect(key: Long, coordinates: LayoutCoordinates): IntArray {
        val p = coordinates.positionInRoot()
        if (p.x != Math.round(p.x).toFloat() || p.y != Math.round(p.y).toFloat()) {
            nonInteger = "posición no entera en $key: $p"
        }
        return intArrayOf(
            Math.round(p.x),
            Math.round(p.y),
            coordinates.size.width,
            coordinates.size.height,
        )
    }
}

// --- Lectura de valores --------------------------------------------------------

fun JsonObject.str(name: String): String? = (this[name] as? JsonPrimitive)?.content

fun JsonObject.int(name: String): Int? = (this[name] as? JsonPrimitive)?.intOrNull

fun JsonObject.bool(name: String, default: Boolean): Boolean =
    (this[name] as? JsonPrimitive)?.booleanOrNull ?: default

fun parseFloat(e: JsonElement?): Float =
    when {
        e == null || e is JsonNull -> Float.NaN
        else ->
            when (val s = e.jsonPrimitive.content) {
                "Infinity", "inf" -> Float.POSITIVE_INFINITY
                "-Infinity", "-inf" -> Float.NEGATIVE_INFINITY
                "NaN" -> Float.NaN
                else -> s.toFloat()
            }
    }

/** Dp; `null` o ausente es Dp.Unspecified. */
fun JsonObject.dp(name: String): Dp = Dp(parseFloat(this[name]))

fun JsonObject.dpOr0(name: String): Dp = if (this.containsKey(name)) dp(name) else Dp(0f)

fun parseConstraint(e: JsonElement): Int {
    val p = e.jsonPrimitive
    return if (p.content == "inf") Constraints.Infinity else p.content.toInt()
}

fun parseHorizontal(e: JsonElement): Alignment.Horizontal =
    if (e is JsonObject) {
        e["bias"]?.let { BiasAlignment.Horizontal(parseFloat(it)) }
            ?: BiasAbsoluteAlignment.Horizontal(parseFloat(e["absoluteBias"]))
    } else {
        when (val s = e.jsonPrimitive.content) {
            "Start" -> Alignment.Start
            "CenterHorizontally" -> Alignment.CenterHorizontally
            "End" -> Alignment.End
            "Left" -> AbsoluteAlignment.Left
            "Right" -> AbsoluteAlignment.Right
            else -> error("alineación horizontal desconocida: $s")
        }
    }

fun parseVertical(e: JsonElement): Alignment.Vertical =
    if (e is JsonObject) {
        BiasAlignment.Vertical(parseFloat(e["bias"]))
    } else {
        when (val s = e.jsonPrimitive.content) {
            "Top" -> Alignment.Top
            "CenterVertically" -> Alignment.CenterVertically
            "Bottom" -> Alignment.Bottom
            else -> error("alineación vertical desconocida: $s")
        }
    }

fun parseAlignment(e: JsonElement): Alignment =
    if (e is JsonObject) {
        e["bias"]?.jsonArray?.let { BiasAlignment(parseFloat(it[0]), parseFloat(it[1])) }
            ?: e["absoluteBias"]!!.jsonArray.let {
                BiasAbsoluteAlignment(parseFloat(it[0]), parseFloat(it[1]))
            }
    } else {
        when (val s = e.jsonPrimitive.content) {
            "TopStart" -> Alignment.TopStart
            "TopCenter" -> Alignment.TopCenter
            "TopEnd" -> Alignment.TopEnd
            "CenterStart" -> Alignment.CenterStart
            "Center" -> Alignment.Center
            "CenterEnd" -> Alignment.CenterEnd
            "BottomStart" -> Alignment.BottomStart
            "BottomCenter" -> Alignment.BottomCenter
            "BottomEnd" -> Alignment.BottomEnd
            "TopLeft" -> AbsoluteAlignment.TopLeft
            "TopRight" -> AbsoluteAlignment.TopRight
            "CenterLeft" -> AbsoluteAlignment.CenterLeft
            "CenterRight" -> AbsoluteAlignment.CenterRight
            "BottomLeft" -> AbsoluteAlignment.BottomLeft
            "BottomRight" -> AbsoluteAlignment.BottomRight
            else -> error("alineación desconocida: $s")
        }
    }

/** Disposición de Row. */
fun parseHArrangement(e: JsonElement): Arrangement.Horizontal {
    if (e is JsonObject) {
        e["spacedBy"]?.let { s ->
            val space = Dp(parseFloat(s))
            return e["horizontal"]?.let { Arrangement.spacedBy(space, parseHorizontal(it)) }
                ?: Arrangement.spacedBy(space)
        }
        e["absoluteSpacedBy"]?.let { s ->
            val space = Dp(parseFloat(s))
            return e["horizontal"]?.let {
                Arrangement.Absolute.spacedBy(space, parseHorizontal(it))
            } ?: Arrangement.Absolute.spacedBy(space)
        }
        e["alignedHorizontal"]?.let { return Arrangement.aligned(parseHorizontal(it)) }
        e["absoluteAligned"]?.let { return Arrangement.Absolute.aligned(parseHorizontal(it)) }
        error("disposición horizontal desconocida: $e")
    }
    return when (val s = e.jsonPrimitive.content) {
        "Start" -> Arrangement.Start
        "End" -> Arrangement.End
        "Center" -> Arrangement.Center
        "SpaceEvenly" -> Arrangement.SpaceEvenly
        "SpaceBetween" -> Arrangement.SpaceBetween
        "SpaceAround" -> Arrangement.SpaceAround
        "Absolute.Left" -> Arrangement.Absolute.Left
        "Absolute.Center" -> Arrangement.Absolute.Center
        "Absolute.Right" -> Arrangement.Absolute.Right
        "Absolute.SpaceBetween" -> Arrangement.Absolute.SpaceBetween
        "Absolute.SpaceEvenly" -> Arrangement.Absolute.SpaceEvenly
        "Absolute.SpaceAround" -> Arrangement.Absolute.SpaceAround
        else -> error("disposición horizontal desconocida: $s")
    }
}

/** Disposición de Column. */
fun parseVArrangement(e: JsonElement): Arrangement.Vertical {
    if (e is JsonObject) {
        e["spacedBy"]?.let { s ->
            val space = Dp(parseFloat(s))
            return e["vertical"]?.let { Arrangement.spacedBy(space, parseVertical(it)) }
                ?: Arrangement.spacedBy(space)
        }
        e["absoluteSpacedBy"]?.let { s ->
            val space = Dp(parseFloat(s))
            return e["vertical"]?.let { Arrangement.Absolute.spacedBy(space, parseVertical(it)) }
                ?: Arrangement.Absolute.spacedBy(space)
        }
        e["alignedVertical"]?.let { return Arrangement.aligned(parseVertical(it)) }
        error("disposición vertical desconocida: $e")
    }
    return when (val s = e.jsonPrimitive.content) {
        "Top" -> Arrangement.Top
        "Bottom" -> Arrangement.Bottom
        "Center" -> Arrangement.Center
        "SpaceEvenly" -> Arrangement.SpaceEvenly
        "SpaceBetween" -> Arrangement.SpaceBetween
        "SpaceAround" -> Arrangement.SpaceAround
        else -> error("disposición vertical desconocida: $s")
    }
}

// --- Hoja de prueba ------------------------------------------------------------

/**
 * Hoja determinista: mide `constraints.constrain(w, h)`, sus intrínsecas son
 * fijas (por defecto w y h) y publica FirstBaseline/LastBaseline si los tiene.
 */
class TestLeafPolicy(
    private val w: Int,
    private val h: Int,
    private val first: Int?,
    private val last: Int?,
    private val minW: Int,
    private val maxW: Int,
    private val minH: Int,
    private val maxH: Int,
) : MeasurePolicy {
    override fun MeasureScope.measure(
        measurables: List<Measurable>,
        constraints: Constraints,
    ): MeasureResult {
        val lines = buildMap<AlignmentLine, Int> {
            first?.let { put(FirstBaseline, it) }
            last?.let { put(LastBaseline, it) }
        }
        return layout(constraints.constrainWidth(w), constraints.constrainHeight(h), lines) {}
    }

    override fun IntrinsicMeasureScope.minIntrinsicWidth(
        measurables: List<IntrinsicMeasurable>,
        height: Int,
    ): Int = minW

    override fun IntrinsicMeasureScope.maxIntrinsicWidth(
        measurables: List<IntrinsicMeasurable>,
        height: Int,
    ): Int = maxW

    override fun IntrinsicMeasureScope.minIntrinsicHeight(
        measurables: List<IntrinsicMeasurable>,
        width: Int,
    ): Int = minH

    override fun IntrinsicMeasureScope.maxIntrinsicHeight(
        measurables: List<IntrinsicMeasurable>,
        width: Int,
    ): Int = maxH
}

// --- Composición -----------------------------------------------------------------

/** Ámbito del padre, para los modificadores que solo existen dentro de él. */
class Scopes(val box: BoxScope? = null, val row: RowScope? = null, val column: ColumnScope? = null)

/**
 * Instancias de los ámbitos para usar un modificador fuera de su contenedor,
 * como hace Kotlin cuando se captura un `Modifier` creado en otro ámbito (el
 * padre lee solo los datos que entiende).
 */
fun <T> scopeInstance(name: String): T {
    @Suppress("UNCHECKED_CAST")
    return Class.forName("androidx.compose.foundation.layout.$name").getField("INSTANCE").get(null) as T
}

val boxInstance: BoxScope = scopeInstance("BoxScopeInstance")
val rowInstance: RowScope = scopeInstance("RowScopeInstance")
val columnInstance: ColumnScope = scopeInstance("ColumnScopeInstance")

@Composable
fun chain(key: Long, mods: JsonArray, rec: Record, scopes: Scopes): Modifier {
    var m: Modifier = Modifier.onGloballyPositioned { rec.outer[key] = rec.rect(key, it) }
    val lastScroll =
        mods.indexOfLast {
            val t = it.jsonObject.str("type")
            t == "verticalScroll" || t == "horizontalScroll"
        }
    mods.forEachIndexed { index, element ->
        val o = element.jsonObject
        if (index == lastScroll) {
            m = m.onGloballyPositioned { rec.viewport[key] = rec.rect(key, it) }
        }
        m =
            when (val type = o.str("type")) {
                "padding" ->
                    m.padding(
                        start = o.dpOr0("start"),
                        top = o.dpOr0("top"),
                        end = o.dpOr0("end"),
                        bottom = o.dpOr0("bottom"),
                    )
                "absolutePadding" ->
                    m.absolutePadding(
                        left = o.dpOr0("left"),
                        top = o.dpOr0("top"),
                        right = o.dpOr0("right"),
                        bottom = o.dpOr0("bottom"),
                    )
                "size" ->
                    if (o.bool("enforceIncoming", true)) {
                        m.sizeIn(o.dp("minWidth"), o.dp("minHeight"), o.dp("maxWidth"), o.dp("maxHeight"))
                    } else {
                        m.requiredSizeIn(
                            o.dp("minWidth"),
                            o.dp("minHeight"),
                            o.dp("maxWidth"),
                            o.dp("maxHeight"),
                        )
                    }
                "fillMaxWidth" -> m.fillMaxWidth(parseFloat(o["fraction"]))
                "fillMaxHeight" -> m.fillMaxHeight(parseFloat(o["fraction"]))
                "fillMaxSize" -> m.fillMaxSize(parseFloat(o["fraction"]))
                "wrapContentWidth" ->
                    m.wrapContentWidth(parseHorizontal(o["align"]!!), o.bool("unbounded", false))
                "wrapContentHeight" ->
                    m.wrapContentHeight(parseVertical(o["align"]!!), o.bool("unbounded", false))
                "wrapContentSize" ->
                    m.wrapContentSize(parseAlignment(o["align"]!!), o.bool("unbounded", false))
                "defaultMinSize" -> m.defaultMinSize(o.dp("minWidth"), o.dp("minHeight"))
                "offset" -> m.offset(o.dpOr0("x"), o.dpOr0("y"))
                "absoluteOffset" -> m.absoluteOffset(o.dpOr0("x"), o.dpOr0("y"))
                "aspectRatio" ->
                    m.aspectRatio(
                        parseFloat(o["ratio"]),
                        o.bool("matchHeightConstraintsFirst", false),
                    )
                "intrinsicWidth" -> {
                    val size = IntrinsicSize.valueOf(o.str("size")!!)
                    if (o.bool("enforceIncoming", true)) m.width(size) else m.requiredWidth(size)
                }
                "intrinsicHeight" -> {
                    val size = IntrinsicSize.valueOf(o.str("size")!!)
                    if (o.bool("enforceIncoming", true)) m.height(size) else m.requiredHeight(size)
                }
                "verticalScroll" -> m.verticalScroll(rememberScrollState())
                "horizontalScroll" -> m.horizontalScroll(rememberScrollState())
                "weight" -> {
                    val w = parseFloat(o["weight"])
                    val fill = o.bool("fill", true)
                    scopes.column?.run { m.weight(w, fill) }
                        ?: (scopes.row ?: rowInstance).run { m.weight(w, fill) }
                }
                "align" ->
                    when {
                        o.containsKey("box") ->
                            (scopes.box ?: boxInstance).run { m.align(parseAlignment(o["box"]!!)) }
                        o.containsKey("vertical") ->
                            (scopes.row ?: rowInstance).run { m.align(parseVertical(o["vertical"]!!)) }
                        else ->
                            (scopes.column ?: columnInstance).run {
                                m.align(parseHorizontal(o["horizontal"]!!))
                            }
                    }
                "matchParentSize" -> (scopes.box ?: boxInstance).run { m.matchParentSize() }
                "alignByBaseline" -> (scopes.row ?: rowInstance).run { m.alignByBaseline() }
                "alignBy" ->
                    (scopes.row ?: rowInstance).run {
                        m.alignBy(if (o.str("line") == "Last") LastBaseline else FirstBaseline)
                    }
                else -> error("modificador desconocido: $type")
            }
    }
    return m.onGloballyPositioned { rec.inner[key] = rec.rect(key, it) }
}

@Composable
fun NodeView(node: JsonObject, rec: Record, scopes: Scopes) {
    val key = node["key"]!!.jsonPrimitive.content.toLong()
    val modifier = chain(key, node["modifiers"]?.jsonArray ?: JsonArray(emptyList()), rec, scopes)
    val children = node["children"]?.jsonArray ?: JsonArray(emptyList())
    when (val kind = node.str("kind")) {
        "box" ->
            Box(
                modifier = modifier,
                contentAlignment = node["contentAlignment"]?.let(::parseAlignment) ?: Alignment.TopStart,
                propagateMinConstraints = node.bool("propagateMinConstraints", false),
            ) {
                val scope = Scopes(box = this)
                children.forEach { NodeView(it.jsonObject, rec, scope) }
            }
        "row" ->
            Row(
                modifier = modifier,
                horizontalArrangement =
                    node["arrangement"]?.let(::parseHArrangement) ?: Arrangement.Start,
                verticalAlignment = node["verticalAlignment"]?.let(::parseVertical) ?: Alignment.Top,
            ) {
                val scope = Scopes(row = this)
                children.forEach { NodeView(it.jsonObject, rec, scope) }
            }
        "column" ->
            Column(
                modifier = modifier,
                verticalArrangement = node["arrangement"]?.let(::parseVArrangement) ?: Arrangement.Top,
                horizontalAlignment =
                    node["horizontalAlignment"]?.let(::parseHorizontal) ?: Alignment.Start,
            ) {
                val scope = Scopes(column = this)
                children.forEach { NodeView(it.jsonObject, rec, scope) }
            }
        "leaf" -> {
            val w = node.int("width")!!
            val h = node.int("height")!!
            val intr = node["intrinsics"]?.jsonArray?.map { it.jsonPrimitive.content.toInt() }
            Layout(
                modifier = modifier,
                measurePolicy =
                    TestLeafPolicy(
                        w,
                        h,
                        node.int("firstBaseline"),
                        node.int("lastBaseline"),
                        intr?.get(0) ?: w,
                        intr?.get(1) ?: w,
                        intr?.get(2) ?: h,
                        intr?.get(3) ?: h,
                    ),
            )
        }
        "spacer" -> Spacer(modifier)
        "dialogButtons" ->
            AlertDialogFlowRow(
                mainAxisSpacing = node.dp("mainAxisSpacing"),
                crossAxisSpacing = node.dp("crossAxisSpacing"),
                modifier = modifier,
            ) {
                children.forEach { NodeView(it.jsonObject, rec, Scopes()) }
            }
        else -> error("tipo de nodo desconocido: $kind")
    }
}

// --- Ejecución -------------------------------------------------------------------

@OptIn(ExperimentalComposeUiApi::class)
fun runFixture(fixture: JsonObject): JsonObject {
    val name = fixture.str("name")!!
    val density = Density(parseFloat(fixture["density"]), fixture["fontScale"]?.let(::parseFloat) ?: 1f)
    val direction =
        if (fixture.str("layoutDirection") == "Rtl") LayoutDirection.Rtl else LayoutDirection.Ltr
    val c = fixture["constraints"]!!.jsonArray.map(::parseConstraint)
    val root = fixture["root"]!!.jsonObject
    val rec = Record()
    var error: Throwable? = null
    var scene: ImageComposeScene? = null
    try {
        val constraints = Constraints(c[0], c[1], c[2], c[3])
        scene =
            ImageComposeScene(
                width = 64,
                height = 64,
                density = density,
                layoutDirection = direction,
            ) {
                CompositionLocalProvider(
                    LocalDensity provides density,
                    LocalLayoutDirection provides direction,
                ) {
                    // Envoltorio de la raíz: mide con las restricciones del caso y
                    // coloca en (0, 0) con `place` (sin reflejo RTL).
                    Layout(content = { NodeView(root, rec, Scopes()) }) { measurables, incoming ->
                        val placeable = measurables.first().measure(constraints)
                        layout(incoming.maxWidth, incoming.maxHeight) { placeable.place(0, 0) }
                    }
                }
            }
        scene.render()
    } catch (t: Throwable) {
        error = t
    } finally {
        try {
            scene?.close()
        } catch (_: Throwable) {}
    }
    val out = LinkedHashMap<String, JsonElement>()
    out["name"] = JsonPrimitive(name)
    if (error != null) {
        out["error"] = JsonPrimitive("${error::class.simpleName}: ${error.message?.lineSequence()?.first()}")
        return JsonObject(out)
    }
    rec.nonInteger?.let { error("$name: $it") }
    check(rec.outer.isNotEmpty()) { "$name: no se recibió ningún onGloballyPositioned" }
    val rects =
        rec.outer.keys.sorted().map { key ->
            val o = rec.outer[key]!!
            val i = rec.inner[key] ?: error("$name: falta inner de $key")
            JsonArray((listOf(key.toInt()) + o.toList() + i.toList()).map { JsonPrimitive(it) })
        }
    out["rects"] = JsonArray(rects)
    if (rec.viewport.isNotEmpty()) {
        out["viewports"] =
            JsonArray(
                rec.viewport.keys.sorted().map { key ->
                    JsonArray((listOf(key.toInt()) + rec.viewport[key]!!.toList()).map { JsonPrimitive(it) })
                }
            )
    }
    return JsonObject(out)
}

fun main(args: Array<String>) {
    require(args.size == 2) { "uso: oracle <dir de fixtures> <dir de goldens>" }
    val fixturesDir = File(args[0])
    val goldensDir = File(args[1]).apply { mkdirs() }
    val files = fixturesDir.listFiles { f -> f.extension == "json" }!!.sortedBy { it.name }
    var total = 0
    var errors = 0
    for (file in files) {
        val doc = Json.parseToJsonElement(file.readText()).jsonObject
        val fixtures = doc["fixtures"]!!.jsonArray
        val results = fixtures.map { runFixture(it.jsonObject) }
        total += results.size
        errors += results.count { it.containsKey("error") }
        val text = buildString {
            append("{\n")
            append("  \"composeMultiplatform\": \"$COMPOSE_MULTIPLATFORM\",\n")
            append("  \"jetpackCompose\": \"$JETPACK_COMPOSE\",\n")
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
        println("${file.name}: ${results.size} casos")
    }
    println("total: $total casos, $errors con excepción de Compose")
}
