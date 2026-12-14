//! Entorno que da el anfitrión y aspecto que pide la app.
//!
//! El aspecto equivale a lo que una app de Compose decide en su raíz:
//! `MaterialTheme(colorScheme = if (oscuro) darkColorScheme() else
//! lightColorScheme())`, `LocalDensity` con otra escala de fuente y
//! `LocalLayoutDirection`. Lo declara la app en función de su estado
//! ([`crate::App::appearance`]) y el motor lo envía al anfitrión solo cuando
//! cambia, antes del lote de parches de esa misma composición.

use std::path::PathBuf;

/// Datos del dispositivo al crear la ventana.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Env {
    /// Carpeta privada de la app (`Context.getFilesDir()`), para datos
    /// persistentes con [`crate::storage::AtomicFile`].
    pub files_dir: Option<PathBuf>,
    /// Idioma de la configuración (BCP 47, p. ej. `es-ES`).
    pub locale: String,
    /// El sistema está en modo oscuro.
    pub system_dark: bool,
    /// Escala de fuente del sistema (`Configuration.fontScale`).
    pub system_font_scale: f32,
    /// Nivel de API de Android (`Build.VERSION.SDK_INT`); 0 si no se sabe.
    pub sdk_int: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    /// Sigue al sistema.
    #[default]
    System = 0,
    Light = 1,
    Dark = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DirectionMode {
    /// La del idioma del sistema.
    #[default]
    System = 0,
    Ltr = 1,
    Rtl = 2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    pub theme: ThemeMode,
    /// Multiplica la escala de fuente del sistema (1,0 = sin cambio).
    pub text_scale: f32,
    pub direction: DirectionMode,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            theme: ThemeMode::System,
            text_scale: 1.0,
            direction: DirectionMode::System,
        }
    }
}

impl Appearance {
    /// Codificación para el anfitrión: `tema:u8 escala:f32 dirección:u8`.
    pub fn encode(&self) -> [u8; 6] {
        let s = self.text_scale.to_le_bytes();
        [
            self.theme as u8,
            s[0],
            s[1],
            s[2],
            s[3],
            self.direction as u8,
        ]
    }
}
