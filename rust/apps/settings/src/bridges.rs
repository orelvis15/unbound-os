//! Puentes de Tor: la sección de Ajustes y su pantalla.
//!
//! Quien decide es el servicio del túnel (net/policy/src/bridges.rs): si las
//! líneas valen, con cuáles sale Tor y cuándo se queda bloqueado. Aquí solo
//! se pide y se explica. Las líneas no se escriben en ningún registro.

use unbound_ui::{
    AlertDialog, Arrangement, DialogButton, KeyboardOptions, KeyboardType, Modifier, TextStyle, Ui,
    dp,
};

use crate::Msg;

pub const TITLE: &str = "Puentes de Tor";
pub const ADD: &str = "Añadir puentes";
pub const CHANGE: &str = "Cambiar puentes";
/// Botón del asistente: quien lo necesita aún no puede conectar.
pub const SETUP_ADD: &str = "¿Tu red bloquea Tor? Añade puentes";
pub const INTRO: &str = "Si tu red bloquea Tor, o no quieres que vea que lo usas, un puente te conecta por una dirección que no está en la lista pública. Pega los que te dieron, uno por línea: sirven los webtunnel, los obfs4, los snowflake y los directos.";
pub const WHERE: &str = "Para conseguirlos desde otro dispositivo: la web bridges.torproject.org, el bot @GetBridgesBot de Telegram o un correo a bridges@torproject.org desde Gmail o Riseup.";
pub const HINT: &str = "obfs4 dirección:puerto huella cert=… iat-mode=0";
pub const SAVE: &str = "Guardar";
pub const CLEAR: &str = "Dejar de usar puentes";
pub const CANCEL: &str = crate::CANCEL;
pub const SAVED: &str = "Puentes guardados: Tor solo saldrá a través de ellos.";
pub const CLEARED: &str = "Puentes quitados.";
pub const CLEAR_TITLE: &str = "¿Dejar de usar puentes?";
pub const CLEAR_MSG: &str = "Tor usará los de la configuración firmada, si los trae. Si no, se conectará directamente: tu red podrá ver que usas Tor y quizá lo bloquee.";

/// `IUnboundTunnel.BRIDGES_*`.
pub const PLAN_DIRECT: i32 = 0;
pub const PLAN_OWN: i32 = 1;
pub const PLAN_BUNDLE: i32 = 2;
pub const PLAN_LOCKED: i32 = 3;
pub const PLAN_EXPIRED: i32 = 4;
pub const PLAN_LOST: i32 = 5;

/// `IUnboundTunnel.BRIDGE_*`.
pub const REASON_OK: i32 = 0;
pub const REASON_TOO_LONG: i32 = 2;
pub const REASON_STORAGE: i32 = 10;

/// Más texto que esto no se manda al servicio: no son puentes, y una llamada
/// entre procesos tiene un límite de 1 MB.
pub const MAX_BYTES: usize = 128 * 1024;

/// Lo que dice el servicio (`unbound.tunnel.bridges`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bridges {
    /// `PLAN_*`.
    pub plan: i32,
    /// Puentes con los que sale Tor.
    pub count: i32,
    /// Los propios, uno por línea.
    pub own: String,
}

impl Bridges {
    /// `plan:i32 cuántos:i32 propios:UTF-8`.
    pub fn decode(b: &[u8]) -> Option<Bridges> {
        let (head, own) = b.split_at_checked(8)?;
        Some(Bridges {
            plan: i32::from_le_bytes(head[..4].try_into().unwrap()),
            count: i32::from_le_bytes(head[4..].try_into().unwrap()),
            own: std::str::from_utf8(own).ok()?.to_string(),
        })
    }

    /// Frase de la sección.
    pub fn summary(&self) -> String {
        let n = self.count;
        match self.plan {
            PLAN_DIRECT => {
                "Sin puentes: Tor se conecta directamente y tu red puede ver que lo usas.".into()
            }
            PLAN_OWN if n == 1 => "Tor sale por un puente tuyo.".into(),
            PLAN_OWN => format!("Tor sale por {n} puentes tuyos."),
            PLAN_BUNDLE if n == 1 => "Tor sale por un puente de la configuración firmada.".into(),
            PLAN_BUNDLE => format!("Tor sale por {n} puentes de la configuración firmada."),
            PLAN_LOCKED => "Desbloquea el teléfono para leer los puentes.".into(),
            PLAN_EXPIRED => "Los puentes venían en una configuración que ya no está vigente: Tor está bloqueado hasta que añadas otros o dejes de usarlos.".into(),
            PLAN_LOST => "Los puentes que usabas ya no están: Tor está bloqueado hasta que añadas otros o dejes de usarlos.".into(),
            _ => String::new(),
        }
    }

    /// Hay algo que dejar de usar (los de un paquete vigente se cambian
    /// importando otro paquete o añadiendo propios).
    pub fn can_clear(&self) -> bool {
        matches!(self.plan, PLAN_OWN | PLAN_EXPIRED | PLAN_LOST)
    }
}

/// Por qué no se guardaron, con la línea si se sabe.
pub fn error_text(reason: i32, line: i32) -> String {
    let why = match reason {
        1 => "Pega al menos un puente.",
        REASON_TOO_LONG => "Es demasiado largo para ser un puente.",
        3 => "Hay más de 64 puentes.",
        4 => "No es la línea de un puente.",
        5 => "Este tipo de puente aún no funciona aquí. Pide puentes webtunnel, obfs4 o snowflake.",
        6 => "Falta la dirección IP con su puerto, o no es válida.",
        7 => "Falta la huella de 40 caracteres, o está cortada.",
        8 => "Falta «cert=», o está cortado. Copia la línea entera.",
        9 => "Sobra algo en la línea, o está repetido.",
        REASON_STORAGE => "No se pudieron guardar. Desbloquea el teléfono y prueba otra vez.",
        11 => "Falta la dirección web («url=https://…»), o no es válida.",
        12 => "Faltan los servidores («ice=stun:…»), o no son válidos.",
        _ => "No se aceptan estos puentes.",
    };
    if line > 0 {
        format!("Línea {line}: {why}")
    } else {
        why.to_string()
    }
}

/// La pantalla abierta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    pub text: String,
    /// `(motivo, línea)` del último intento.
    pub error: Option<(i32, i32)>,
    /// Diálogo de dejar de usarlos abierto.
    pub clearing: bool,
    /// Petición al servicio sin contestar: otro toque no manda otra.
    pub busy: bool,
    /// La persona ya escribió: lo que conteste el servicio no lo pisa.
    pub touched: bool,
}

impl Edit {
    /// `diálogo:u8 tocado:u8 motivo:i32 línea:i32 texto:UTF-8`.
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(u8::from(self.clearing));
        out.push(u8::from(self.touched));
        let (reason, line) = self.error.unwrap_or((REASON_OK, 0));
        out.extend_from_slice(&reason.to_le_bytes());
        out.extend_from_slice(&line.to_le_bytes());
        out.extend_from_slice(self.text.as_bytes());
    }

    pub fn decode(b: &[u8]) -> Option<Edit> {
        let (head, text) = b.split_at_checked(10)?;
        let reason = i32::from_le_bytes(head[2..6].try_into().unwrap());
        let line = i32::from_le_bytes(head[6..].try_into().unwrap());
        Some(Edit {
            text: std::str::from_utf8(text).ok()?.to_string(),
            error: (reason != REASON_OK).then_some((reason, line)),
            clearing: head[0] == 1,
            busy: false,
            touched: head[1] == 1,
        })
    }
}

/// Sección de la pantalla principal.
pub fn section(ui: &mut Ui<Msg>, b: Option<&Bridges>) {
    ui.text("bridges-title", TITLE)
        .style(TextStyle::Title)
        .heading()
        .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
    if let Some(b) = b {
        ui.text("bridges-summary", b.summary())
            .test_tag("bridges-summary");
    }
    let label = match b {
        Some(b) if b.plan != PLAN_DIRECT => CHANGE,
        _ => ADD,
    };
    ui.button("bridges-open", label, Msg::OpenBridges)
        .test_tag("bridges-open");
}

/// La pantalla para pegarlos.
pub fn screen(ui: &mut Ui<Msg>, edit: &Edit, b: Option<&Bridges>) {
    ui.vertical_scroll("bridges", |ui| {
        ui.text("bridges-heading", TITLE)
            .style(TextStyle::Headline)
            .heading()
            .test_tag("bridges-heading");
        ui.text("bridges-intro", INTRO).test_tag("bridges-intro");
        ui.text("bridges-where", WHERE)
            .style(TextStyle::BodySmall)
            .test_tag("bridges-where");
        ui.text_field("bridges-field", edit.text.as_str(), Msg::BridgesText)
            .placeholder(HINT)
            // Son direcciones y claves: el teclado no debe corregirlas.
            .keyboard(KeyboardOptions {
                auto_correct: false,
                keyboard_type: KeyboardType::Text,
                single_line: false,
                ..KeyboardOptions::default()
            })
            .modifier(Modifier::new().fill_max_width())
            .test_tag("bridges-field");
        if let Some((reason, line)) = edit.error {
            ui.text("bridges-error", error_text(reason, line))
                .live_region()
                .test_tag("bridges-error");
        }
        ui.button("bridges-save", SAVE, Msg::SaveBridges)
            .enabled(!edit.busy)
            .modifier(
                Modifier::new()
                    .fill_max_width()
                    .padding_each(0.0, 8.0, 0.0, 0.0),
            )
            .test_tag("bridges-save");
        if b.is_some_and(Bridges::can_clear) {
            ui.button("bridges-clear", CLEAR, Msg::AskClearBridges)
                .text_button()
                .enabled(!edit.busy)
                .test_tag("bridges-clear");
        }
        ui.button("bridges-cancel", CANCEL, Msg::CloseBridges)
            .text_button()
            .test_tag("bridges-cancel");
        if edit.clearing {
            ui.alert_dialog(
                "bridges-confirm",
                AlertDialog::new(
                    Msg::KeepBridges,
                    DialogButton::new(CLEAR, Msg::ClearBridges).test_tag("confirm"),
                )
                .dismiss_button(DialogButton::new(CANCEL, Msg::KeepBridges).test_tag("dismiss"))
                .title(CLEAR_TITLE)
                .text(CLEAR_MSG)
                .test_tags("dialog-title", "dialog-text"),
            );
        }
    })
    .modifier(Modifier::new().fill_max_size().padding(24.0))
    .arrangement(Arrangement::SpacedBy(dp(8.0)));
}
