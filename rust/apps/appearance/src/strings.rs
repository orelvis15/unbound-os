//! Textos de la pantalla en cada idioma. Los nombres de idioma se muestran
//! siempre en su propio idioma, como en los ajustes de Android.

use crate::prefs::Lang;

pub struct Strings {
    pub title: &'static str,
    pub theme: &'static str,
    pub theme_system: &'static str,
    pub theme_light: &'static str,
    pub theme_dark: &'static str,
    pub size: &'static str,
    pub size_normal: &'static str,
    pub size_large: &'static str,
    pub size_larger: &'static str,
    pub language: &'static str,
    pub preview: &'static str,
    pub preview_text: &'static str,
    pub save_error: &'static str,
}

pub const LANGUAGE_NAMES: [(Lang, &str); 3] = [
    (Lang::Es, "Español"),
    (Lang::En, "English"),
    (Lang::Ar, "العربية"),
];

const ES: Strings = Strings {
    title: "Aspecto",
    theme: "Tema",
    theme_system: "Según el sistema",
    theme_light: "Claro",
    theme_dark: "Oscuro",
    size: "Tamaño del texto",
    size_normal: "Normal",
    size_large: "Grande",
    size_larger: "Muy grande",
    language: "Idioma",
    preview: "Vista previa",
    preview_text: "Así se verá el texto en las aplicaciones de Unbound.",
    save_error: "No se pudieron guardar las preferencias.",
};

const EN: Strings = Strings {
    title: "Appearance",
    theme: "Theme",
    theme_system: "System default",
    theme_light: "Light",
    theme_dark: "Dark",
    size: "Text size",
    size_normal: "Default",
    size_large: "Large",
    size_larger: "Largest",
    language: "Language",
    preview: "Preview",
    preview_text: "This is how text will look in Unbound apps.",
    save_error: "Couldn't save your preferences.",
};

const AR: Strings = Strings {
    title: "المظهر",
    theme: "السمة",
    theme_system: "حسب النظام",
    theme_light: "فاتح",
    theme_dark: "داكن",
    size: "حجم النص",
    size_normal: "عادي",
    size_large: "كبير",
    size_larger: "كبير جدًا",
    language: "اللغة",
    preview: "معاينة",
    preview_text: "هكذا سيظهر النص في تطبيقات Unbound.",
    save_error: "تعذّر حفظ التفضيلات.",
};

pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::Es => &ES,
        Lang::En => &EN,
        Lang::Ar => &AR,
    }
}
