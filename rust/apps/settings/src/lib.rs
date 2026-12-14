//! APP-1 y APP-6 (Parte II §25): estado de Unbound y cambio de modo.
//!
//! Prueba decisiva: el indicador nunca muestra protección tras una
//! desconexión. Reglas:
//!
//! - Solo se muestra «Protegido» con una instantánea de la vinculación vigente.
//! - Al perder la vinculación (muerte del servicio, desvinculación o fallo al
//!   vincular) la pantalla pasa a «Sin verificar» enseguida.
//! - Cada vinculación tiene una época creciente. Un evento de una época ya
//!   perdida o anterior a la última vista es atrasado y se descarta: no puede
//!   devolver «Protegido».
//! - El estado verificado nunca se guarda: tras rotar o tras la muerte del
//!   proceso se vuelve a «Sin verificar» hasta la siguiente instantánea.
//!
//! APP-6: el modo se cambia solo tras confirmarlo en un diálogo. Cada
//! confirmación pide exactamente un cambio al servicio (`ctx.call`, que el
//! anfitrión hace una sola vez); cancelar, atrás o tocar fuera no cambian
//! nada. El modo pendiente de confirmar se guarda, así que el diálogo vuelve
//! tras rotar o tras la muerte del proceso (como `rememberSaveable`).
//!
//! Importar un paquete de configuración firmado: el botón abre el selector
//! de documentos ([`platform::OPEN_DOCUMENT`]) y el documento llega por
//! [`platform::DOCUMENT`], aunque la pantalla se haya recreado o el proceso
//! haya muerto con el selector delante (como `OpenDocument` de Compose). Cada
//! documento leído pide exactamente una importación al servicio.
//!
//! Los textos son los de la app Java (`apps/settings`), comprobados uno a uno.

pub mod status;

use unbound_ui::{
    AlertDialog, App, CallResult, Ctx, DialogButton, Modifier, PlatformEvent, Subscription,
    TextStyle, Ui, platform,
};

use status::{Event, TunnelStatus};

/// Fuente de la plataforma con el estado del túnel.
pub const SOURCE: &str = "unbound.tunnel.status";

pub const UNVERIFIED: &str = "Sin verificar";
/// `R.string.tunnel_missing` de la app Java.
pub const TUNNEL_MISSING: &str = "El servicio de túnel no está disponible.";
pub const WAITING: &str = "Conectando con el servicio de túnel…";
pub const ISOLATION_YES: &str = "Circuitos Tor separados por aplicación.";
pub const ISOLATION_NO: &str = "Sin separación fiable de circuitos por aplicación.";
pub const NO_ENGINE: &str = "El motor de red no está instalado: el tráfico permanece bloqueado.";
pub const NO_LOCKDOWN: &str = "El sistema no está bloqueando conexiones sin VPN. Actívalo en Ajustes → Red → VPN → Unbound: «VPN siempre activa» y «Bloquear conexiones sin VPN».";
pub const OPEN_VPN_SETTINGS: &str = "Abrir ajustes de VPN";
pub const CONFIRM_MODE_MSG: &str = "El tráfico quedará bloqueado mientras se conecta y verifica el nuevo modo. Nunca se cambia de modo sin tu confirmación.";
pub const CONFIRM: &str = "Cambiar";
pub const CANCEL: &str = "Cancelar";
pub const NOT_CONFIGURED: &str =
    "Modo guardado, pero sin configuración VPN: el tráfico sigue bloqueado.";
pub const DEVICE_KEY: &str = "Clave pública WireGuard del equipo";
pub const DEVICE_KEY_COPIED: &str = "Clave copiada";
/// Lo que muestra la app Java sin clave.
pub const NO_KEY: &str = "—";
pub const IMPORT_CONFIG: &str = "Importar configuración firmada";
pub const IMPORT_OK: &str = "Configuración importada y verificada.";
pub const IMPORT_BAD_SIGNATURE: &str = "Firma no válida: no se importó nada.";
pub const IMPORT_EXPIRED: &str = "Configuración vencida o reloj incorrecto.";
pub const IMPORT_INVALID: &str = "Archivo no válido.";
/// `MAX_IMPORT` de la app Java: un paquete mayor no se lee.
pub const MAX_IMPORT: u32 = 64 * 1024;

/// `R.string.confirm_mode_title` con el nombre del modo.
pub fn confirm_mode_title(mode: i32) -> String {
    format!("¿Cambiar a {}?", status::mode_name(mode))
}

/// Órdenes del túnel que atiende el anfitrión (`TunnelActions.java`).
pub mod action {
    /// `requestModeChangeNonce` y `setMode(modo, nonce)`. Argumentos
    /// `modo:u8`; resultado `código:i32` (`IUnboundTunnel.RESULT_*`).
    pub const SET_MODE: &str = "unbound.tunnel.setMode";
    /// `getDevicePublicKey()`: UTF-8; vacío si el servicio no tiene clave.
    pub const DEVICE_KEY: &str = "unbound.tunnel.deviceKey";
    /// Actividad de consentimiento VPN del túnel (`ACTION_VPN_CONSENT`).
    pub const REQUEST_CONSENT: &str = "unbound.tunnel.requestConsent";
    /// `Settings.ACTION_VPN_SETTINGS`.
    pub const OPEN_VPN_SETTINGS: &str = "unbound.settings.openVpn";
    /// `importConfig(paquete)`: los argumentos son el paquete; resultado
    /// `código:i32`.
    pub const IMPORT_CONFIG: &str = "unbound.tunnel.importConfig";
}

/// `IUnboundTunnel.RESULT_*`.
pub const RESULT_OK: i32 = 0;
pub const RESULT_NEEDS_CONSENT: i32 = 1;
pub const RESULT_NOT_CONFIGURED: i32 = 2;
pub const RESULT_BAD_SIGNATURE: i32 = 3;
pub const RESULT_EXPIRED: i32 = 4;

/// Orden de las opciones, como en la app Java.
pub const MODES: [(i32, &str); 4] = [
    (status::MODE_TOR, "mode-tor"),
    (status::MODE_VPN, "mode-vpn"),
    (status::MODE_LOCAL, "mode-local"),
    (status::MODE_BLOCK, "mode-block"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Platform(PlatformEvent),
    /// Se pulsó una opción de modo.
    Pick(i32),
    /// «Cambiar» en el diálogo.
    Confirm,
    /// «Cancelar», atrás o un toque fuera del diálogo.
    Cancel,
    /// Respuesta de `setMode`.
    ModeSet(CallResult),
    /// Clave del equipo leída en la vinculación `epoch`.
    DeviceKey {
        epoch: u32,
        result: CallResult,
    },
    CopyKey,
    OpenVpnSettings,
    /// «Importar configuración firmada».
    Import,
    /// Respuesta de abrir el selector.
    PickerOpened(CallResult),
    /// Resultado del selector ([`platform::DOCUMENT`]).
    Document(PlatformEvent),
    /// Respuesta de `importConfig`.
    Imported(CallResult),
    /// Respuesta de una orden sin consecuencias (aviso, portapapeles…).
    Done,
}

/// Qué sabe la pantalla del túnel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Aún no llegó nada de la fuente.
    Waiting,
    /// Instantánea de la vinculación vigente.
    Verified { epoch: u32, status: TunnelStatus },
    /// Se perdió la vinculación: lo mostrado no está comprobado.
    Unverified,
}

#[derive(Debug)]
pub struct Settings {
    pub link: Link,
    /// Épocas menores que esta son atrasadas.
    pub floor: u32,
    /// Eventos descartados por atrasados o ilegibles (diagnóstico).
    pub stale: u64,
    /// Modo elegido que espera confirmación (diálogo abierto). Se guarda.
    pub pending: Option<i32>,
    /// Clave del equipo y la vinculación en que se leyó.
    pub device_key: Option<(u32, String)>,
    /// Vinculación cuya clave ya se pidió.
    key_requested: Option<u32>,
    /// Cambios de modo pedidos al servicio (diagnóstico y pruebas).
    pub mode_requests: u32,
    /// El selector está abierto: otro toque no abre un segundo.
    pub picking: bool,
    /// Importaciones pedidas al servicio (diagnóstico y pruebas).
    pub imports: u32,
}

/// Estado guardado: `1 modo:i32` con un diálogo abierto.
fn encode_saved(pending: Option<i32>) -> Option<Vec<u8>> {
    pending.map(|m| {
        let mut v = vec![1];
        v.extend_from_slice(&m.to_le_bytes());
        v
    })
}

fn decode_saved(b: Option<&[u8]>) -> Option<i32> {
    match b? {
        [1, a, b, c, d] => {
            let m = i32::from_le_bytes([*a, *b, *c, *d]);
            MODES.iter().any(|(x, _)| *x == m).then_some(m)
        }
        _ => None,
    }
}

impl Settings {
    fn apply(&mut self, ev: PlatformEvent) {
        match ev {
            PlatformEvent::Lost => self.link = Link::Unverified,
            PlatformEvent::Data(bytes) => match status::decode(&bytes) {
                Ok(Event::Lost { epoch }) => {
                    self.floor = self.floor.max(epoch.saturating_add(1));
                    self.link = Link::Unverified;
                }
                Ok(Event::Status { epoch, status }) => {
                    if epoch < self.floor {
                        self.stale += 1;
                        return;
                    }
                    if let Link::Verified { epoch: current, .. } = &self.link
                        && epoch < *current
                    {
                        self.stale += 1;
                        return;
                    }
                    self.floor = epoch;
                    self.link = Link::Verified { epoch, status };
                }
                // Formato desconocido: no se puede afirmar nada.
                Err(_) => {
                    self.stale += 1;
                    self.link = Link::Unverified;
                }
            },
        }
    }

    /// Clave del equipo leída en la vinculación vigente, o [`NO_KEY`].
    pub fn shown_key(&self) -> &str {
        match (&self.device_key, &self.link) {
            (Some((e, k)), Link::Verified { epoch, .. }) if e == epoch => k,
            _ => NO_KEY,
        }
    }

    /// Lo que anuncia el indicador.
    pub fn headline(&self) -> &'static str {
        match &self.link {
            Link::Verified { status, .. } => status::label(status.state),
            _ => UNVERIFIED,
        }
    }
}

impl App for Settings {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        // Nada verificado sobrevive a la recreación; el diálogo sí.
        Settings {
            link: Link::Waiting,
            floor: 0,
            stale: 0,
            pending: decode_saved(saved),
            device_key: None,
            key_requested: None,
            mode_requests: 0,
            picking: false,
            imports: 0,
        }
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Platform(ev) => {
                self.apply(ev);
                // Como la app Java al conectar: la clave se lee en cada
                // vinculación nueva.
                if let Link::Verified { epoch, .. } = self.link
                    && self.key_requested != Some(epoch)
                {
                    self.key_requested = Some(epoch);
                    ctx.call(action::DEVICE_KEY, Vec::new(), move |result| {
                        Some(Msg::DeviceKey { epoch, result })
                    });
                }
            }
            Msg::Pick(mode) => {
                let current = match &self.link {
                    Link::Verified { status, .. } => Some(status.requested_mode),
                    _ => None,
                };
                // Elegir el modo vigente no pide nada (RadioGroup no avisa).
                if current.is_some() && current != Some(mode) && self.pending.is_none() {
                    self.pending = Some(mode);
                }
            }
            Msg::Cancel => self.pending = None,
            Msg::Confirm => {
                // Una confirmación, un cambio: el diálogo se cierra antes de
                // que llegue la respuesta y un segundo toque ya no lo ve.
                if let Some(mode) = self.pending.take() {
                    self.mode_requests += 1;
                    ctx.call(action::SET_MODE, vec![mode as u8], |r| {
                        Some(Msg::ModeSet(r))
                    });
                }
            }
            Msg::ModeSet(r) => match r {
                CallResult::Ok(b) if b.len() == 4 => {
                    match i32::from_le_bytes([b[0], b[1], b[2], b[3]]) {
                        RESULT_NOT_CONFIGURED => toast(ctx, NOT_CONFIGURED, true),
                        RESULT_NEEDS_CONSENT => {
                            ctx.call(action::REQUEST_CONSENT, Vec::new(), |_| Some(Msg::Done))
                        }
                        // OK, DENIED, INVALID…: el estado nuevo llega por la
                        // suscripción (la app Java vuelve a leerlo).
                        _ => {}
                    }
                }
                // Servicio ausente o caído (RemoteException en la app Java).
                _ => toast(ctx, TUNNEL_MISSING, true),
            },
            Msg::DeviceKey { epoch, result } => {
                let key = match result {
                    CallResult::Ok(b) if !b.is_empty() => {
                        String::from_utf8(b).unwrap_or_else(|_| NO_KEY.to_string())
                    }
                    _ => NO_KEY.to_string(),
                };
                if self.key_requested == Some(epoch) {
                    self.device_key = Some((epoch, key));
                }
            }
            Msg::CopyKey => {
                // Como la app Java: «—» no se copia.
                let key = self.shown_key();
                if key.chars().count() > 2 {
                    ctx.call(
                        platform::CLIPBOARD_COPY,
                        platform::clipboard_copy("wg", key),
                        |_| Some(Msg::Done),
                    );
                    toast(ctx, DEVICE_KEY_COPIED, false);
                }
            }
            Msg::OpenVpnSettings => {
                ctx.call(action::OPEN_VPN_SETTINGS, Vec::new(), |_| Some(Msg::Done))
            }
            Msg::Import => {
                if !self.picking {
                    self.picking = true;
                    ctx.call(
                        platform::OPEN_DOCUMENT,
                        platform::open_document(MAX_IMPORT),
                        |r| Some(Msg::PickerOpened(r)),
                    );
                }
            }
            Msg::PickerOpened(r) => {
                // Sin selector (ActivityNotFoundException en la app Java).
                if !matches!(r, CallResult::Ok(_)) {
                    self.picking = false;
                    toast(ctx, IMPORT_INVALID, true);
                }
            }
            Msg::Document(PlatformEvent::Data(b)) => {
                self.picking = false;
                match platform::Document::decode(&b) {
                    Some(platform::Document::Cancelled) => {}
                    Some(platform::Document::Read(bundle))
                        if bundle.len() <= MAX_IMPORT as usize =>
                    {
                        self.imports += 1;
                        ctx.call(action::IMPORT_CONFIG, bundle, |r| Some(Msg::Imported(r)));
                    }
                    // Mayor que el límite, ilegible o un formato desconocido.
                    _ => toast(ctx, IMPORT_INVALID, true),
                }
            }
            Msg::Document(PlatformEvent::Lost) => self.picking = false,
            Msg::Imported(r) => {
                let text = match r {
                    CallResult::Ok(b) if b.len() == 4 => {
                        match i32::from_le_bytes([b[0], b[1], b[2], b[3]]) {
                            RESULT_OK => IMPORT_OK,
                            RESULT_BAD_SIGNATURE => IMPORT_BAD_SIGNATURE,
                            RESULT_EXPIRED => IMPORT_EXPIRED,
                            _ => IMPORT_INVALID,
                        }
                    }
                    // Servicio ausente o caído (RemoteException).
                    _ => TUNNEL_MISSING,
                };
                toast(ctx, text, true);
            }
            Msg::Done => {}
        }
    }

    fn save(&self) -> Option<Vec<u8>> {
        encode_saved(self.pending)
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.vertical_scroll("screen", |ui| {
            ui.text("app", "Unbound")
                .style(TextStyle::Headline)
                .heading()
                .test_tag("app");
            ui.text("status-title", "Estado")
                .style(TextStyle::Title)
                .heading()
                .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
            ui.text("state", self.headline())
                .style(TextStyle::Title)
                .live_region()
                .test_tag("state");
            match &self.link {
                Link::Waiting => {
                    ui.text("cause", WAITING).test_tag("cause");
                }
                Link::Unverified => {
                    ui.text("cause", TUNNEL_MISSING).test_tag("cause");
                }
                Link::Verified { status: st, .. } => {
                    let cause =
                        status::describe_with_last_failure(st.state, &st.cause, &st.last_failure);
                    if !cause.is_empty() {
                        ui.text("cause", cause).test_tag("cause");
                    }
                    ui.text(
                        "counters",
                        format!(
                            "Recibido {} · Enviado {} · Descartado {} paquetes",
                            st.bytes_in_text, st.bytes_out_text, st.dropped_packets
                        ),
                    )
                    .style(TextStyle::BodySmall)
                    .test_tag("counters");
                    if st.state == status::STATE_READY_TOR {
                        ui.text(
                            "isolation",
                            if st.per_app_isolation {
                                ISOLATION_YES
                            } else {
                                ISOLATION_NO
                            },
                        )
                        .test_tag("isolation");
                    }
                    if !st.engine_available {
                        ui.text("warning", NO_ENGINE).test_tag("warning");
                    } else if !st.lockdown {
                        ui.text("warning", NO_LOCKDOWN).test_tag("warning");
                        ui.button("open-vpn", OPEN_VPN_SETTINGS, Msg::OpenVpnSettings)
                            .test_tag("open-vpn");
                    }
                    ui.text("mode-title", "Modo")
                        .style(TextStyle::Title)
                        .heading()
                        .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
                    ui.column("modes", |ui| {
                        for (mode, tag) in MODES {
                            // Fila de 56 dp a todo lo ancho, como
                            // Row(Modifier.selectable(...)) de Material 3.
                            ui.radio(
                                tag,
                                status::mode_name(mode),
                                st.requested_mode == mode,
                                Msg::Pick(mode),
                            )
                            .modifier(Modifier::new().fill_max_width().height(56.0))
                            .test_tag(tag);
                        }
                    })
                    .selectable_group()
                    .test_tag("modes");
                    // Como el Button de la app Java: a todo lo ancho y 16 dp
                    // por encima (8 de la columna y 8 propios).
                    ui.button("import", IMPORT_CONFIG, Msg::Import)
                        .modifier(
                            Modifier::new()
                                .fill_max_width()
                                .padding_each(0.0, 8.0, 0.0, 0.0),
                        )
                        .test_tag("import");
                    ui.text("key-title", DEVICE_KEY)
                        .style(TextStyle::Title)
                        .heading()
                        .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
                    ui.text("device-key", self.shown_key())
                        .on_click(Msg::CopyKey)
                        .test_tag("device-key");
                }
            }
            if let Some(mode) = self.pending {
                ui.alert_dialog(
                    "confirm-mode",
                    AlertDialog::new(
                        Msg::Cancel,
                        DialogButton::new(CONFIRM, Msg::Confirm).test_tag("confirm"),
                    )
                    .dismiss_button(DialogButton::new(CANCEL, Msg::Cancel).test_tag("dismiss"))
                    .title(confirm_mode_title(mode))
                    .text(CONFIRM_MODE_MSG)
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
        })
        .modifier(Modifier::new().fill_max_size().padding(24.0))
        .arrangement(unbound_ui::Arrangement::SpacedBy(unbound_ui::dp(8.0)));
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        vec![
            Subscription::platform("tunnel", SOURCE, Vec::new(), |ev| Some(Msg::Platform(ev))),
            // Siempre abierta: el documento puede llegar sin nada verificado
            // (tras la muerte del proceso, antes de la primera instantánea).
            Subscription::platform("document", platform::DOCUMENT, Vec::new(), |ev| {
                Some(Msg::Document(ev))
            }),
        ]
    }
}

fn toast(ctx: &mut Ctx<Msg>, text: &str, long: bool) {
    ctx.call(platform::TOAST, platform::toast(text, long), |_| {
        Some(Msg::Done)
    });
}

unbound_ui_android::export_app!(Settings);

#[cfg(test)]
mod tests {
    use super::status::tests::encode;
    use super::status::*;
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;
    use unbound_ui::{Executor, HostSink, Runtime};

    /// Proveedor falso de instantáneas (§25: primero el falso, luego el real).
    #[derive(Default)]
    struct Host {
        subs: Vec<(u64, String)>,
        calls: Vec<(u64, String, Vec<u8>)>,
    }
    struct Sink(Rc<RefCell<Host>>);
    impl HostSink for Sink {
        fn apply(&mut self, _b: Vec<u8>) {}
        fn subscribe(&mut self, id: u64, source: &str, _args: &[u8]) {
            self.0.borrow_mut().subs.push((id, source.to_string()));
        }
        fn unsubscribe(&mut self, _id: u64) {}
        fn call(&mut self, id: u64, target: &str, args: &[u8]) {
            self.0
                .borrow_mut()
                .calls
                .push((id, target.to_string(), args.to_vec()));
        }
    }
    struct NoExec;
    impl Executor for NoExec {
        fn execute(&self, _job: Box<dyn FnOnce() + Send>) {}
    }

    fn start() -> (Runtime<Settings>, u64) {
        let (rt, id, _) = start_with(None);
        (rt, id)
    }

    fn start_with(saved: Option<&[u8]>) -> (Runtime<Settings>, u64, Rc<RefCell<Host>>) {
        let host = Rc::new(RefCell::new(Host::default()));
        let rt = Runtime::new(
            saved,
            Box::new(Sink(host.clone())),
            Arc::new(NoExec),
            Arc::new(|| {}),
        );
        let id = host
            .borrow()
            .subs
            .iter()
            .find(|s| s.1 == SOURCE)
            .expect("suscripción al túnel")
            .0;
        (rt, id, host)
    }

    /// Órdenes enviadas a `target`, en orden.
    fn calls(host: &Rc<RefCell<Host>>, target: &str) -> Vec<(u64, Vec<u8>)> {
        host.borrow()
            .calls
            .iter()
            .filter(|c| c.1 == target)
            .map(|c| (c.0, c.2.clone()))
            .collect()
    }

    fn tap(rt: &mut Runtime<Settings>, tag: &str) {
        let id = rt.tree().find_by_tag(tag).expect(tag);
        rt.event(id.to_u64(), unbound_ui::EventKind::Click);
    }

    fn verified(rt: &mut Runtime<Settings>, sub: u64, epoch: u32) {
        send(
            rt,
            sub,
            Event::Status {
                epoch,
                status: ready_tor(),
            },
        );
    }

    fn ready_tor() -> TunnelStatus {
        TunnelStatus {
            requested_mode: MODE_TOR,
            state: STATE_READY_TOR,
            cause: "verified".into(),
            lockdown: true,
            engine_available: true,
            per_app_isolation: true,
            bytes_in_text: "12 kB".into(),
            bytes_out_text: "3,4 kB".into(),
            dropped_packets: 7,
            ..TunnelStatus::default()
        }
    }

    fn send(rt: &mut Runtime<Settings>, sub: u64, ev: Event) {
        rt.platform_event(sub, PlatformEvent::Data(encode(&ev)));
    }

    fn shown(rt: &Runtime<Settings>, tag: &str) -> Option<String> {
        rt.tree()
            .find_by_tag(tag)
            .and_then(|id| rt.tree().props(id))
            .map(|p| p.text.clone())
    }

    #[test]
    fn starts_unverified_and_shows_verified_snapshot() {
        let (mut rt, sub) = start();
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        assert_eq!(shown(&rt, "cause").as_deref(), Some(WAITING));
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Protegido por Tor"));
        assert_eq!(
            shown(&rt, "cause").as_deref(),
            Some("Conexión comprobada. (verified)")
        );
        assert_eq!(
            shown(&rt, "counters").as_deref(),
            Some("Recibido 12 kB · Enviado 3,4 kB · Descartado 7 paquetes")
        );
        assert_eq!(shown(&rt, "isolation").as_deref(), Some(ISOLATION_YES));
        assert_eq!(shown(&rt, "warning"), None);
        // El modo pedido es la opción marcada del grupo.
        let s = rt.tree().semantics();
        assert!(s.find("modes").unwrap().selectable_group);
        assert_eq!(shown(&rt, "mode-tor").as_deref(), Some("Tor (recomendado)"));
        assert_eq!(s.find("mode-tor").unwrap().checked, Some(true));
        for tag in ["mode-vpn", "mode-local", "mode-block"] {
            assert_eq!(s.find(tag).unwrap().checked, Some(false), "{tag}");
        }
    }

    #[test]
    fn late_event_from_previous_binding_never_restores_protection() {
        // El caso de §25: vinculación 1 lista, se pierde; la 2 falla; llega
        // tarde un evento de la 1. Debe seguir «Sin verificar».
        let (mut rt, sub) = start();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        send(&mut rt, sub, Event::Lost { epoch: 1 });
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        assert_eq!(shown(&rt, "cause").as_deref(), Some(TUNNEL_MISSING));
        assert_eq!(shown(&rt, "counters"), None, "sin cifras no verificadas");
        send(&mut rt, sub, Event::Lost { epoch: 2 });
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 2,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        assert_eq!(rt.app().stale, 2);
        // La vinculación 3 sí vale.
        let mut vpn = ready_tor();
        vpn.state = STATE_READY_VPN;
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 3,
                status: vpn,
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Protegido por VPN"));
        assert_eq!(shown(&rt, "isolation"), None, "solo en modo Tor");
    }

    #[test]
    fn older_epoch_after_newer_snapshot_is_stale() {
        let (mut rt, sub) = start();
        let mut blocked = ready_tor();
        blocked.state = STATE_BLOCKED;
        blocked.cause = "bootstrap-timeout".into();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 5,
                status: blocked,
            },
        );
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 4,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Bloqueado"));
        assert_eq!(rt.app().stale, 1);
    }

    #[test]
    fn source_failure_or_garbage_means_unverified() {
        let (mut rt, sub) = start();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        rt.platform_event(sub, PlatformEvent::Lost);
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Protegido por Tor"));
        rt.platform_event(sub, PlatformEvent::Data(vec![9, 9, 9]));
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
    }

    #[test]
    fn warnings_follow_the_java_screen() {
        let (mut rt, sub) = start();
        let mut st = ready_tor();
        st.lockdown = false;
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: st.clone(),
            },
        );
        assert_eq!(shown(&rt, "warning").as_deref(), Some(NO_LOCKDOWN));
        st.engine_available = false;
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: st,
            },
        );
        assert_eq!(
            shown(&rt, "warning").as_deref(),
            Some(NO_ENGINE),
            "el motor ausente tiene prioridad"
        );
    }

    #[test]
    fn nothing_verified_is_saved() {
        let (mut rt, sub) = start();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        assert_eq!(rt.save(), None);
    }

    #[test]
    fn picking_another_mode_asks_first_and_cancel_changes_nothing() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        // El modo vigente: nada.
        tap(&mut rt, "mode-tor");
        assert_eq!(rt.app().pending, None);
        tap(&mut rt, "mode-vpn");
        assert_eq!(
            shown(&rt, "dialog-title").as_deref(),
            Some("¿Cambiar a VPN rápida (WireGuard)?")
        );
        assert_eq!(shown(&rt, "dialog-text").as_deref(), Some(CONFIRM_MODE_MSG));
        assert_eq!(shown(&rt, "confirm").as_deref(), Some(CONFIRM));
        assert_eq!(shown(&rt, "dismiss").as_deref(), Some(CANCEL));
        // Controlado: la opción marcada sigue siendo el modo del servicio.
        let s = rt.tree().semantics();
        assert_eq!(s.find("mode-tor").unwrap().checked, Some(true));
        assert_eq!(s.find("mode-vpn").unwrap().checked, Some(false));
        tap(&mut rt, "dismiss");
        assert_eq!(shown(&rt, "dialog-title"), None);
        // Atrás o un toque fuera: la misma petición de cierre.
        tap(&mut rt, "mode-local");
        let d = rt
            .tree()
            .semantics()
            .walk()
            .into_iter()
            .find(|n| n.role == unbound_ui::Role::Dialog)
            .unwrap()
            .id;
        rt.event(d.to_u64(), unbound_ui::EventKind::DismissRequest);
        assert_eq!(shown(&rt, "dialog-title"), None);
        assert!(calls(&host, action::SET_MODE).is_empty());
        assert_eq!(rt.app().mode_requests, 0);
    }

    #[test]
    fn one_confirmation_sends_exactly_one_mode_change() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        tap(&mut rt, "mode-block");
        let confirm = rt.tree().find_by_tag("confirm").unwrap().to_u64();
        rt.event(confirm, unbound_ui::EventKind::Click);
        // Un segundo toque sobre el botón ya retirado no cuenta.
        rt.event(confirm, unbound_ui::EventKind::Click);
        rt.send(Msg::Confirm);
        let sent = calls(&host, action::SET_MODE);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1, vec![status::MODE_BLOCK as u8]);
        assert_eq!(shown(&rt, "dialog-title"), None);
        // Volver a mostrar el mismo estado no repite nada.
        verified(&mut rt, sub, 1);
        assert_eq!(calls(&host, action::SET_MODE).len(), 1);
        rt.call_result(sent[0].0, CallResult::Ok(RESULT_OK.to_le_bytes().to_vec()));
        assert!(calls(&host, platform::TOAST).is_empty());
        assert_eq!(rt.app().mode_requests, 1);
    }

    #[test]
    fn results_follow_the_java_screen() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        let confirm_and_answer = |rt: &mut Runtime<Settings>, r: CallResult| {
            tap(rt, "mode-vpn");
            tap(rt, "confirm");
            let id = calls(&host, action::SET_MODE).last().unwrap().0;
            rt.call_result(id, r);
        };
        confirm_and_answer(
            &mut rt,
            CallResult::Ok(RESULT_NOT_CONFIGURED.to_le_bytes().to_vec()),
        );
        assert_eq!(
            calls(&host, platform::TOAST).last().unwrap().1,
            platform::toast(NOT_CONFIGURED, true)
        );
        confirm_and_answer(
            &mut rt,
            CallResult::Ok(RESULT_NEEDS_CONSENT.to_le_bytes().to_vec()),
        );
        assert_eq!(calls(&host, action::REQUEST_CONSENT).len(), 1);
        confirm_and_answer(&mut rt, CallResult::Unavailable);
        assert_eq!(
            calls(&host, platform::TOAST).last().unwrap().1,
            platform::toast(TUNNEL_MISSING, true)
        );
        // Respuesta ilegible: como un servicio caído.
        confirm_and_answer(&mut rt, CallResult::Ok(vec![1]));
        assert_eq!(calls(&host, platform::TOAST).len(), 3);
        // DENIED (6): sin aviso.
        confirm_and_answer(&mut rt, CallResult::Ok(6i32.to_le_bytes().to_vec()));
        assert_eq!(calls(&host, platform::TOAST).len(), 3);
    }

    #[test]
    fn device_key_is_read_once_per_binding_and_copied_on_tap() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        verified(&mut rt, sub, 1);
        let asked = calls(&host, action::DEVICE_KEY);
        assert_eq!(asked.len(), 1);
        assert_eq!(shown(&rt, "device-key").as_deref(), Some(NO_KEY));
        // Sin clave no se copia nada.
        tap(&mut rt, "device-key");
        assert!(calls(&host, platform::CLIPBOARD_COPY).is_empty());
        verified(&mut rt, sub, 2);
        let asked = calls(&host, action::DEVICE_KEY);
        assert_eq!(asked.len(), 2);
        // La respuesta de la vinculación anterior llega tarde: no cuenta.
        rt.call_result(asked[0].0, CallResult::Ok(b"vieja".to_vec()));
        assert_eq!(shown(&rt, "device-key").as_deref(), Some(NO_KEY));
        rt.call_result(asked[1].0, CallResult::Ok(b"AbC=".to_vec()));
        assert_eq!(shown(&rt, "device-key").as_deref(), Some("AbC="));
        tap(&mut rt, "device-key");
        assert_eq!(
            calls(&host, platform::CLIPBOARD_COPY)[0].1,
            platform::clipboard_copy("wg", "AbC=")
        );
        assert_eq!(
            calls(&host, platform::TOAST).last().unwrap().1,
            platform::toast(DEVICE_KEY_COPIED, false)
        );
    }

    fn document_sub(host: &Rc<RefCell<Host>>) -> u64 {
        host.borrow()
            .subs
            .iter()
            .find(|s| s.1 == platform::DOCUMENT)
            .expect("suscripción al selector")
            .0
    }

    fn picked(rt: &mut Runtime<Settings>, host: &Rc<RefCell<Host>>, doc: &[u8]) {
        let sub = document_sub(host);
        rt.platform_event(sub, PlatformEvent::Data(doc.to_vec()));
    }

    fn last_toast(host: &Rc<RefCell<Host>>) -> Option<Vec<u8>> {
        calls(host, platform::TOAST).last().map(|c| c.1.clone())
    }

    #[test]
    fn import_opens_one_picker_and_imports_each_document_once() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        assert_eq!(shown(&rt, "import").as_deref(), Some(IMPORT_CONFIG));
        tap(&mut rt, "import");
        tap(&mut rt, "import");
        let opened = calls(&host, platform::OPEN_DOCUMENT);
        assert_eq!(opened.len(), 1, "un segundo toque no abre otro selector");
        assert_eq!(opened[0].1, platform::open_document(MAX_IMPORT));
        rt.call_result(opened[0].0, CallResult::Ok(Vec::new()));
        let mut doc = vec![1, 0];
        doc.extend_from_slice(b"{paquete}");
        picked(&mut rt, &host, &doc);
        let imported = calls(&host, action::IMPORT_CONFIG);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].1, b"{paquete}");
        assert!(!rt.app().picking);
        rt.call_result(
            imported[0].0,
            CallResult::Ok(RESULT_OK.to_le_bytes().to_vec()),
        );
        assert_eq!(last_toast(&host), Some(platform::toast(IMPORT_OK, true)));
        // Cancelar: nada que importar ni avisar.
        tap(&mut rt, "import");
        picked(&mut rt, &host, &[1, 1]);
        assert_eq!(calls(&host, action::IMPORT_CONFIG).len(), 1);
        assert_eq!(calls(&host, platform::TOAST).len(), 1);
        assert_eq!(calls(&host, platform::OPEN_DOCUMENT).len(), 2);
    }

    #[test]
    fn import_results_follow_the_java_screen() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        let answer = |rt: &mut Runtime<Settings>, r: CallResult| {
            picked(rt, &host, &[1, 0, b'x']);
            let id = calls(&host, action::IMPORT_CONFIG).last().unwrap().0;
            rt.call_result(id, r);
        };
        for (code, text) in [
            (RESULT_BAD_SIGNATURE, IMPORT_BAD_SIGNATURE),
            (RESULT_EXPIRED, IMPORT_EXPIRED),
            (5, IMPORT_INVALID),
            (6, IMPORT_INVALID),
        ] {
            answer(&mut rt, CallResult::Ok(code.to_le_bytes().to_vec()));
            assert_eq!(
                last_toast(&host),
                Some(platform::toast(text, true)),
                "{code}"
            );
        }
        answer(&mut rt, CallResult::Unavailable);
        assert_eq!(
            last_toast(&host),
            Some(platform::toast(TUNNEL_MISSING, true))
        );
        answer(&mut rt, CallResult::Ok(vec![0]));
        assert_eq!(
            last_toast(&host),
            Some(platform::toast(TUNNEL_MISSING, true))
        );
        // Demasiado grande, ilegible o desconocido: no se llama al servicio.
        let before = calls(&host, action::IMPORT_CONFIG).len();
        for doc in [&[1u8, 2][..], &[1, 3], &[9, 0, 1]] {
            picked(&mut rt, &host, doc);
            assert_eq!(
                last_toast(&host),
                Some(platform::toast(IMPORT_INVALID, true))
            );
        }
        let mut big = vec![1, 0];
        big.resize(2 + MAX_IMPORT as usize + 1, 0);
        picked(&mut rt, &host, &big);
        assert_eq!(calls(&host, action::IMPORT_CONFIG).len(), before);
        // Justo en el límite sí se pide.
        big.pop();
        picked(&mut rt, &host, &big);
        assert_eq!(calls(&host, action::IMPORT_CONFIG).len(), before + 1);
        // Sin selector en el sistema.
        tap(&mut rt, "import");
        let id = calls(&host, platform::OPEN_DOCUMENT).last().unwrap().0;
        rt.call_result(id, CallResult::Unavailable);
        assert!(!rt.app().picking);
        assert_eq!(
            last_toast(&host),
            Some(platform::toast(IMPORT_INVALID, true))
        );
    }

    #[test]
    fn document_arriving_before_any_snapshot_is_imported() {
        // Proceso nuevo tras morir con el selector delante: el resultado llega
        // antes de la primera instantánea del túnel.
        let (mut rt, _sub, host) = start_with(None);
        assert_eq!(shown(&rt, "import"), None);
        picked(&mut rt, &host, &[1, 0, b'p']);
        assert_eq!(calls(&host, action::IMPORT_CONFIG).len(), 1);
        assert_eq!(rt.app().imports, 1);
    }

    #[test]
    fn open_vpn_settings_only_without_lockdown() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        assert_eq!(shown(&rt, "open-vpn"), None);
        let mut st = ready_tor();
        st.lockdown = false;
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: st,
            },
        );
        tap(&mut rt, "open-vpn");
        assert_eq!(calls(&host, action::OPEN_VPN_SETTINGS).len(), 1);
    }

    #[test]
    fn the_open_dialog_survives_recreation_but_nothing_verified_does() {
        let (mut rt, sub, _) = start_with(None);
        verified(&mut rt, sub, 1);
        tap(&mut rt, "mode-local");
        let saved = rt.save().expect("diálogo abierto");
        let (rt2, _, host2) = start_with(Some(&saved));
        assert_eq!(shown(&rt2, "state").as_deref(), Some(UNVERIFIED));
        assert_eq!(
            shown(&rt2, "dialog-title").as_deref(),
            Some("¿Cambiar a Solo malla?")
        );
        assert!(calls(&host2, action::SET_MODE).is_empty());
        // Un guardado ilegible o de un modo desconocido no abre nada.
        let (rt3, _, _) = start_with(Some(&[1, 9, 0, 0, 0]));
        assert_eq!(rt3.app().pending, None);
        let (rt4, _, _) = start_with(Some(&[7]));
        assert_eq!(rt4.app().pending, None);
    }

    #[test]
    fn the_dialog_is_material_and_announces_its_pane() {
        let (mut rt, sub, _) = start_with(None);
        verified(&mut rt, sub, 1);
        tap(&mut rt, "mode-vpn");
        let s = rt.tree().semantics();
        let dialog = s
            .walk()
            .into_iter()
            .find(|n| n.role == unbound_ui::Role::Dialog)
            .expect("diálogo");
        assert!(
            dialog
                .walk()
                .iter()
                .any(|n| n.pane_title == Some(unbound_ui::PaneTitle::Dialog))
        );
        let confirm = rt.tree().find_by_tag("confirm").unwrap();
        assert_eq!(
            rt.tree().props(confirm).unwrap().button_style,
            unbound_ui::ButtonStyle::Text
        );
    }

    #[test]
    fn indicator_is_a_live_region_and_titles_are_headings() {
        let (rt, _) = start();
        let s = rt.tree().semantics();
        assert!(s.find("state").unwrap().live_region);
        assert!(s.find("app").unwrap().heading);
    }
}
