package com.neomambi.unbound.ref.appearance

/** Los mismos textos que rust/apps/appearance/src/strings.rs. */
class Strings(
    val title: String,
    val theme: String,
    val themeSystem: String,
    val themeLight: String,
    val themeDark: String,
    val size: String,
    val sizeNormal: String,
    val sizeLarge: String,
    val sizeLarger: String,
    val language: String,
    val preview: String,
    val previewText: String,
    val saveError: String,
)

val LANGUAGE_NAMES = listOf(Prefs.LANG_ES to "Español", Prefs.LANG_EN to "English", Prefs.LANG_AR to "العربية")

private val ES = Strings(
    title = "Aspecto",
    theme = "Tema",
    themeSystem = "Según el sistema",
    themeLight = "Claro",
    themeDark = "Oscuro",
    size = "Tamaño del texto",
    sizeNormal = "Normal",
    sizeLarge = "Grande",
    sizeLarger = "Muy grande",
    language = "Idioma",
    preview = "Vista previa",
    previewText = "Así se verá el texto en las aplicaciones de Unbound.",
    saveError = "No se pudieron guardar las preferencias.",
)

private val EN = Strings(
    title = "Appearance",
    theme = "Theme",
    themeSystem = "System default",
    themeLight = "Light",
    themeDark = "Dark",
    size = "Text size",
    sizeNormal = "Default",
    sizeLarge = "Large",
    sizeLarger = "Largest",
    language = "Language",
    preview = "Preview",
    previewText = "This is how text will look in Unbound apps.",
    saveError = "Couldn't save your preferences.",
)

private val AR = Strings(
    title = "المظهر",
    theme = "السمة",
    themeSystem = "حسب النظام",
    themeLight = "فاتح",
    themeDark = "داكن",
    size = "حجم النص",
    sizeNormal = "عادي",
    sizeLarge = "كبير",
    sizeLarger = "كبير جدًا",
    language = "اللغة",
    preview = "معاينة",
    previewText = "هكذا سيظهر النص في تطبيقات Unbound.",
    saveError = "تعذّر حفظ التفضيلات.",
)

fun strings(lang: Int) = when (lang) {
    Prefs.LANG_EN -> EN
    Prefs.LANG_AR -> AR
    else -> ES
}
