package com.neomambi.unbound.ref.launcher

import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.LauncherApps
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.os.UserHandle
import android.os.UserManager
import com.android.launcher3.search.StringMatcherUtility
import com.android.launcher3.util.LabelComparator
import java.util.concurrent.Executors

/** Una actividad de inicio, como la que guarda AppInfo de Launcher3. */
data class LauncherApp(
    val label: String,
    val component: ComponentName,
    val user: UserHandle,
    val serial: Long,
    val enabled: Boolean,
    val searchable: Boolean,
    /**
     * Lo que anuncia TalkBack si no es la etiqueta: Launcher3 pone
     * `contentDescription = getUserBadgedLabel(title, user)`
     * (BaseIconCache) y, si la app está desactivada, la envuelve en
     * `disabled_app_label` (BubbleTextView.applyLabel).
     */
    val description: String? = null,
) {
    val key: String get() = "${component.packageName}/${component.className}#$serial"
}

/**
 * AppInfoComparator de Launcher3 (src/com/android/launcher3/allapps/AppInfoComparator.java)
 * sobre LauncherApp: etiqueta con LabelComparator, después ComponentName y
 * por último el perfil (el propio primero, luego por número de serie). La
 * rama del perfil propio devuelve -1 aunque los dos lo sean, como el original.
 */
class AppComparator : Comparator<LauncherApp> {
    private val labels = LabelComparator()
    private val me = Process.myUserHandle()

    override fun compare(a: LauncherApp, b: LauncherApp): Int {
        var result = labels.compare(a.label, b.label)
        if (result != 0) return result
        result = a.component.compareTo(b.component)
        if (result != 0) return result
        return if (me == a.user) -1 else a.serial.compareTo(b.serial)
    }
}

/**
 * Utilities.trim de Launcher3 (src/com/android/launcher3/Utilities.java): el
 * título que muestra y ordena (IconCache.applyCacheEntry). Las expresiones de
 * Kotlin son las de java.util.regex; el último paso es String.trim() de Java
 * (todo lo ≤ U+0020), no el trim() de Kotlin.
 */
private val TRIM_PATTERN = Regex("(^\\h+|\\h+$)")

fun trim(s: CharSequence?): String =
    if (s == null) "" else s.toString().replace(TRIM_PATTERN, "").trim { it <= ' ' }

/** DefaultAppSearchAlgorithm.MAX_RESULTS_COUNT. */
const val MAX_RESULTS = 5

/** `disabled_app_label` de Launcher3 (values-es-rUS). */
const val DISABLED_APP_LABEL = "Se inhabilitó %1\$s"

/**
 * DefaultAppSearchAlgorithm.getTitleMatchResult sobre las apps que admiten
 * búsqueda (isSearchableApp), ya ordenadas.
 */
fun searchApps(apps: List<LauncherApp>, query: String): List<LauncherApp> {
    val queryTextLower = query.lowercase(java.util.Locale.getDefault())
    val matcher = StringMatcherUtility.StringMatcher.getInstance()
    val result = ArrayList<LauncherApp>()
    for (info in apps) {
        if (result.size >= MAX_RESULTS) break
        if (!info.searchable) continue
        if (StringMatcherUtility.matches(queryTextLower, info.label, matcher)) {
            result.add(info)
        }
    }
    return result
}

/**
 * Lectura de LauncherApps para cada perfil, de nuevo en cada aviso (como
 * apps/ui-launcher/.../Apps.java). [onApps] llega en el hilo principal.
 */
class AppsRepository(private val context: Context, private val onApps: (List<LauncherApp>) -> Unit) {
    private val la = context.getSystemService(LauncherApps::class.java)
    private val um = context.getSystemService(UserManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private var scheduled = false

    private val read = Runnable {
        scheduled = false
        worker.execute {
            val list = snapshot()
            main.post { onApps(list) }
        }
    }

    private fun schedule() {
        if (!scheduled) {
            scheduled = true
            main.post(read)
        }
    }

    private val callback = object : LauncherApps.Callback() {
        override fun onPackageRemoved(packageName: String, user: UserHandle) = schedule()
        override fun onPackageAdded(packageName: String, user: UserHandle) = schedule()
        override fun onPackageChanged(packageName: String, user: UserHandle) = schedule()
        override fun onPackagesAvailable(p: Array<out String>, user: UserHandle, replacing: Boolean) = schedule()
        override fun onPackagesUnavailable(p: Array<out String>, user: UserHandle, replacing: Boolean) = schedule()
        override fun onPackagesSuspended(p: Array<out String>, user: UserHandle) = schedule()
        override fun onPackagesUnsuspended(p: Array<out String>, user: UserHandle) = schedule()
    }

    private val profiles = object : BroadcastReceiver() {
        override fun onReceive(c: Context, intent: Intent) = schedule()
    }

    fun start() {
        la.registerCallback(callback, main)
        val f = IntentFilter().apply {
            addAction(Intent.ACTION_MANAGED_PROFILE_ADDED)
            addAction(Intent.ACTION_MANAGED_PROFILE_REMOVED)
            addAction(Intent.ACTION_MANAGED_PROFILE_AVAILABLE)
            addAction(Intent.ACTION_MANAGED_PROFILE_UNAVAILABLE)
            addAction(Intent.ACTION_MANAGED_PROFILE_UNLOCKED)
            if (Build.VERSION.SDK_INT >= 31) {
                addAction(Intent.ACTION_PROFILE_ACCESSIBLE)
                addAction(Intent.ACTION_PROFILE_INACCESSIBLE)
            }
        }
        if (Build.VERSION.SDK_INT >= 33) {
            context.registerReceiver(profiles, f, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(profiles, f)
        }
        schedule()
    }

    fun stop() {
        la.unregisterCallback(callback)
        context.unregisterReceiver(profiles)
        main.removeCallbacks(read)
        scheduled = false
    }

    private fun snapshot(): List<LauncherApp> {
        val me = Process.myUserHandle()
        val seen = HashSet<String>()
        val out = ArrayList<LauncherApp>()
        for (u in la.profiles) {
            val own = u == me
            val serial = um.getSerialNumberForUser(u)
            val quiet = !own && um.isQuietModeEnabled(u)
            val unlocked = um.isUserUnlocked(u)
            for (info in la.getActivityList(null, u)) {
                val label = trim(info.label)
                val badged = context.packageManager.getUserBadgedLabel(info.label, u).toString()
                val spoken = if (quiet) DISABLED_APP_LABEL.format(badged) else badged
                val app = LauncherApp(
                    label = label,
                    component = info.componentName,
                    user = u,
                    serial = serial,
                    enabled = !quiet,
                    searchable = own || (unlocked && !quiet),
                    description = spoken.takeIf { it != label && it != info.label.toString() },
                )
                if (seen.add(app.key)) out.add(app)
            }
        }
        return out.sortedWith(AppComparator())
    }
}
