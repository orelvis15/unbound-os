//! Salida a Tor por la malla ([docs/SALIDA-MALLA.md]): los dos interruptores de
//! la sección «Malla local».
//!
//! - **Usar**: sin red propia y en modo Tor, Tor sale por un contacto. Lo
//!   guarda y lo aplica el túnel (`setMeshEgress`); se lee en cada vinculación.
//! - **Compartir**: los contactos verificados sin red salen a Tor por este
//!   teléfono. Lo guarda el servicio de malla (`allowEgress`) con una cuota y un
//!   plazo; activarlo pide confirmación porque gasta datos y batería y la red ve
//!   más Tor, apagarlo no.
//!
//! Quien decide es cada servicio; aquí solo se pide y se explica. El diálogo no
//! se guarda: tras recrear la pantalla no queda abierto, y no compartir es lo
//! seguro.
//!
//! [docs/SALIDA-MALLA.md]: ../../../../docs/SALIDA-MALLA.md

use unbound_ui::{AlertDialog, DialogButton, Modifier, TextStyle, Ui};

use crate::Msg;

pub const USE: &str = "Sin red, salir a Tor por un contacto";
pub const USE_HELP: &str = "En modo Tor, si el teléfono se queda sin red, Tor sale por un contacto verificado de la malla que comparta su conexión. Tu contacto ve cuánto tráfico pasa, pero no qué es ni adónde va.";
pub const SHARE: &str = "Compartir mi conexión con mis contactos";
pub const SHARE_HELP: &str = "Tus contactos verificados que se queden sin red podrán salir a Tor por este teléfono. Solo llegan a relés de Tor: no ves lo que hacen.";
pub const SHARE_TITLE: &str = "¿Compartir tu conexión?";
pub const SHARE_MSG: &str = "Durante 24 horas y hasta 200 MB, tus contactos verificados que no tengan red podrán salir a Tor por este teléfono. Gasta tus datos y tu batería, y tu red verá más tráfico de Tor. No ves lo que hacen, ni ellos lo que haces tú.";
pub const SHARE_CONFIRM: &str = "Compartir";
pub const MESH_MISSING: &str = "No se pudo cambiar: el servicio de malla no responde.";

/// Cuota de cada activación: Tor en los dos sentidos.
pub const QUOTA: i64 = 200_000_000;
/// Plazo de cada activación.
pub const DURATION_MS: i64 = 24 * 60 * 60 * 1000;

/// Órdenes que atiende el anfitrión.
pub mod action {
    /// `getMeshEgress()` del túnel: resultado `activado:u8`. No disponible con
    /// un túnel anterior a la salida por la malla.
    pub const USE: &str = "unbound.tunnel.meshEgress";
    /// `setMeshEgress(activado)`: argumentos `activado:u8`; resultado
    /// `activado:u8`, ya guardado.
    pub const SET_USE: &str = "unbound.tunnel.setMeshEgress";
    /// `allowEgress` del servicio de malla: argumentos `activado:u8 cuota:i64
    /// duración_ms:i64` (el anfitrión pone el vencimiento con su reloj).
    pub const SHARE: &str = "unbound.mesh.allowEgress";
}

/// Lo que dice el servicio de malla de su salida (detrás del resumen).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    /// Comparte ahora: activado y sin vencer.
    pub active: bool,
    pub quota: i64,
    pub used: i64,
    /// Milisegundos de época.
    pub expires_at: i64,
}

impl Share {
    /// `0` (sin salida) o `1 activo:u8 cuota:i64 usado:i64 caduca:i64`.
    /// `None` dentro de `Some` es un servicio sin salida por la malla.
    pub fn decode(b: &[u8]) -> Option<Option<Share>> {
        match b {
            [0] => Some(None),
            [1, a @ (0 | 1), rest @ ..] if rest.len() == 24 => {
                let i = |k: usize| i64::from_le_bytes(rest[k..k + 8].try_into().unwrap());
                Some(Some(Share {
                    active: *a == 1,
                    quota: i(0),
                    used: i(8),
                    expires_at: i(16),
                }))
            }
            _ => None,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut v = vec![1, u8::from(self.active)];
        for x in [self.quota, self.used, self.expires_at] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    /// Lo gastado de la cuota, mientras se comparte.
    pub fn line(&self) -> Option<String> {
        self.active.then(|| {
            format!(
                "Compartiendo: {} de {} usados.",
                megabytes(self.used),
                megabytes(self.quota)
            )
        })
    }
}

/// Megabytes enteros (de 1000 × 1000 bytes, como Android).
pub fn megabytes(b: i64) -> String {
    match b.max(0) / 1_000_000 {
        0 if b > 0 => "menos de 1 MB".to_string(),
        n => format!("{n} MB"),
    }
}

/// Argumentos de [`action::SHARE`].
pub fn share_args(on: bool) -> Vec<u8> {
    let (quota, duration) = if on { (QUOTA, DURATION_MS) } else { (0, 0) };
    let mut v = vec![u8::from(on)];
    v.extend_from_slice(&quota.to_le_bytes());
    v.extend_from_slice(&duration.to_le_bytes());
    v
}

/// Lo que muestra la sección.
pub struct View<'a> {
    /// `None` hasta que conteste el túnel, o con uno que no lo tiene.
    pub use_mesh: Option<bool>,
    pub use_enabled: bool,
    /// `None` sin servicio de malla o sin salida por la malla.
    pub share: Option<&'a Share>,
    pub share_enabled: bool,
    pub confirming: bool,
}

pub fn section(ui: &mut Ui<Msg>, v: &View<'_>) {
    ui.switch(
        "egress-use",
        USE,
        v.use_mesh == Some(true),
        Msg::ToggleMeshEgress,
    )
    .enabled(v.use_enabled)
    .modifier(Modifier::new().fill_max_width())
    .test_tag("egress-use");
    ui.text("egress-use-help", USE_HELP)
        .style(TextStyle::BodySmall)
        .test_tag("egress-use-help");
    ui.switch(
        "egress-share",
        SHARE,
        v.share.is_some_and(|s| s.active),
        Msg::ToggleShare,
    )
    .enabled(v.share_enabled)
    .modifier(Modifier::new().fill_max_width())
    .test_tag("egress-share");
    let help = match v.share.and_then(Share::line) {
        Some(line) => format!("{SHARE_HELP} {line}"),
        None => SHARE_HELP.to_string(),
    };
    ui.text("egress-share-help", help)
        .style(TextStyle::BodySmall)
        .test_tag("egress-share-help");
    if v.confirming {
        ui.alert_dialog(
            "egress-confirm",
            AlertDialog::new(
                Msg::CancelShare,
                DialogButton::new(SHARE_CONFIRM, Msg::ConfirmShare).test_tag("confirm"),
            )
            .dismiss_button(DialogButton::new(crate::CANCEL, Msg::CancelShare).test_tag("dismiss"))
            .title(SHARE_TITLE)
            .text(SHARE_MSG)
            .test_tags("dialog-title", "dialog-text"),
        );
    }
}
