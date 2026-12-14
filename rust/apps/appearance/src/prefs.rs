//! Preferencias y su formato en disco (`appearance.bin`, versión 1):
//! `1 tema:u8 tamaño:u8 idioma:u8`. Lo mismo que escribe la referencia en
//! Compose (`tests/reference/appearance-compose`), para poder comparar.

use unbound_ui::{DirectionMode, ThemeMode};

pub const FILE_NAME: &str = "appearance.bin";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    #[default]
    Normal = 0,
    Large = 1,
    Larger = 2,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Normal, Size::Large, Size::Larger];

    /// Multiplicador sobre la escala de fuente del sistema.
    pub fn scale(self) -> f32 {
        match self {
            Size::Normal => 1.0,
            Size::Large => 1.15,
            Size::Larger => 1.3,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Es = 0,
    En = 1,
    Ar = 2,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Es, Lang::En, Lang::Ar];

    pub fn direction(self) -> DirectionMode {
        match self {
            Lang::Ar => DirectionMode::Rtl,
            _ => DirectionMode::Ltr,
        }
    }

    /// Idioma inicial a partir del de la configuración (BCP 47).
    pub fn from_locale(tag: &str) -> Lang {
        match tag.split(['-', '_']).next().unwrap_or("") {
            "en" => Lang::En,
            "ar" => Lang::Ar,
            _ => Lang::Es,
        }
    }
}

pub const THEMES: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub theme: ThemeMode,
    pub size: Size,
    pub lang: Lang,
}

impl Prefs {
    pub fn encode(&self) -> Vec<u8> {
        vec![1, self.theme as u8, self.size as u8, self.lang as u8]
    }

    /// `None` si el formato no es el esperado: se usan los valores por defecto.
    pub fn decode(b: &[u8]) -> Option<Prefs> {
        let [1, t, s, l] = *b else { return None };
        Some(Prefs {
            theme: *THEMES.get(t as usize)?,
            size: *Size::ALL.get(s as usize)?,
            lang: *Lang::ALL.get(l as usize)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_rejections() {
        for theme in THEMES {
            for size in Size::ALL {
                for lang in Lang::ALL {
                    let p = Prefs { theme, size, lang };
                    assert_eq!(Prefs::decode(&p.encode()), Some(p));
                }
            }
        }
        assert_eq!(Prefs::decode(&[]), None);
        assert_eq!(Prefs::decode(&[2, 0, 0, 0]), None, "otra versión");
        assert_eq!(Prefs::decode(&[1, 3, 0, 0]), None);
        assert_eq!(Prefs::decode(&[1, 0, 0, 0, 0]), None, "sobra un byte");
        assert_eq!(Lang::from_locale("ar-EG"), Lang::Ar);
        assert_eq!(Lang::from_locale("en_US"), Lang::En);
        assert_eq!(Lang::from_locale("es-419"), Lang::Es);
        assert_eq!(Lang::from_locale("fr-FR"), Lang::Es);
    }
}
