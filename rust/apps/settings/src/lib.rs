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
//! APP-8: Ajustes completos, como la app Java.
//!
//! - **Asistente de primera ejecución** (`SetupActivity`): mientras no se haya
//!   hecho (la fuente [`SETUP_SOURCE`] lee la misma preferencia `setup_done`
//!   que la app Java), la pantalla es el asistente. Tor viene preseleccionado.
//!   «Continuar» abre el consentimiento VPN del túnel con resultado
//!   ([`platform::LAUNCH`]); con el permiso concedido pide un solo `setMode`
//!   del modo elegido y, salvo que el túnel siga necesitando consentimiento o
//!   no conteste, marca el asistente como hecho. La elección se guarda, así
//!   que sobrevive a la rotación y a la muerte del proceso con el
//!   consentimiento delante (la app Java vuelve entonces a Tor).
//! - **Malla local** (`MeshSection`): resumen del servicio de malla y un botón
//!   para abrir la app de mensajes, activo solo si está instalada. Debajo, los
//!   dos interruptores de la salida a Tor por la malla ([`egress`]), que la app
//!   Java no tenía.
//!
//! **Puentes de Tor** ([`bridges`]): una sección de Ajustes y una pantalla,
//! también desde el asistente, porque quien está en una red que bloquea Tor
//! los necesita antes de poder conectar. La app Java no la tenía.
//!
//! Los demás textos son los de la app Java (`apps/settings`), comprobados uno a uno.
//! Esta app la sustituye desde el 2026-12-15 con el mismo paquete
//! (`com.neomambi.unbound.settings`); la Java se retiró y sus textos quedan
//! fijados en `tests/golden/java-strings.xml` (`tests/java_texts.rs`).

pub mod bridges;
pub mod egress;
pub mod status;

use unbound_ui::{
    AlertDialog, App, CallResult, Ctx, DialogButton, Modifier, PlatformEvent, Subscription,
    TextStyle, Ui,
    platform::{self, Format},
};

use bridges::{Bridges, Edit};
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

pub const SETUP_TITLE: &str = "Bienvenido a Unbound OS";
pub const SETUP_INTRO: &str = "Este teléfono arranca bloqueado: ninguna aplicación sale a Internet hasta que elijas cómo protegerla y la conexión se verifique.";
pub const SETUP_CHOOSE: &str = "Elige cómo salir a Internet";
pub const SETUP_LIMITS: &str = "Límites: las llamadas, SMS y el módem quedan fuera del túnel. El operador ve que usas un túnel, cuándo y cuánto. Iniciar sesión en una cuenta con tu identidad anula el anonimato.";
pub const SETUP_CONTINUE: &str = "Continuar";
pub const NEEDS_CONSENT: &str = "Hace falta autorizar la VPN de Unbound.";
pub const MESH_TITLE: &str = "Malla local";
pub const MESH_OPEN: &str = "Abrir mensajes locales";
pub const MESH_UNAVAILABLE: &str = "Servicio de malla no disponible.";

/// Modos del asistente y su descripción (`activity_setup.xml`).
pub const SETUP_MODES: [(i32, &str, &str); 3] = [
    (
        status::MODE_TOR,
        "setup-tor",
        "Mayor anonimato: el destino no ve tu dirección y la red no ve el destino. Más lento. Solo TCP: las videollamadas y algunas apps pueden fallar.",
    ),
    (
        status::MODE_VPN,
        "setup-vpn",
        "Más velocidad y compatibilidad. El proveedor VPN ve tu dirección y los destinos. Requiere importar una configuración firmada.",
    ),
    (
        status::MODE_LOCAL,
        "setup-local",
        "Sin Internet. Solo mensajes con teléfonos cercanos.",
    ),
];

/// `R.string.mesh_summary` con el tamaño ya formateado por Android.
pub fn mesh_summary(c: &MeshCounts, size: &str) -> String {
    format!(
        "{} contactos verificados. Cola: {} propios, {} de otros ({}). Reenvío para otros: {}.",
        c.contacts,
        c.own,
        c.relay,
        size,
        if c.relaying {
            "activado"
        } else {
            "desactivado"
        }
    )
}

/// Fuente con `1 hecho:u8`: si el asistente ya se hizo (`SetupState.java`).
pub const SETUP_SOURCE: &str = "unbound.settings.setup";
/// Fuente con el resumen de la malla (`MeshSummarySource.java`).
pub const MESH_SOURCE: &str = "unbound.mesh.summary";
/// Nombre con que el anfitrión abre el consentimiento VPN del túnel con
/// resultado (`StatusActivity.launchers`).
pub const LAUNCH_CONSENT: &str = "consent";

/// Contadores de la malla (`getQueueStatsJson` y `listContactsJson`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshCounts {
    pub contacts: u32,
    pub own: u32,
    pub relay: u32,
    pub bytes: i64,
    pub relaying: bool,
}

/// Lo que se sabe de la malla.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshInfo {
    /// Hay app de mensajes que abrir.
    pub launchable: bool,
    /// `None` sin servicio.
    pub counts: Option<MeshCounts>,
    /// Salida por la malla del servicio; `None` sin servicio o sin salida.
    pub share: Option<egress::Share>,
}

impl MeshInfo {
    /// `1 abrible:u8 0` o `1 abrible:u8 1 contactos:u32 propios:u32
    /// deOtros:u32 bytes:i64 reenvío:u8`, seguido (desde la salida por la
    /// malla) de [`egress::Share::decode`].
    pub fn decode(b: &[u8]) -> Option<MeshInfo> {
        match b {
            [1, l @ (0 | 1), 0] => Some(MeshInfo {
                launchable: *l == 1,
                counts: None,
                share: None,
            }),
            [1, l @ (0 | 1), 1, rest @ ..] if rest.len() >= 21 => {
                let share = match &rest[21..] {
                    [] => None,
                    tail => egress::Share::decode(tail)?,
                };
                let u = |i: usize| u32::from_le_bytes(rest[i..i + 4].try_into().unwrap());
                let relaying = match rest[20] {
                    0 => false,
                    1 => true,
                    _ => return None,
                };
                Some(MeshInfo {
                    launchable: *l == 1,
                    counts: Some(MeshCounts {
                        contacts: u(0),
                        own: u(4),
                        relay: u(8),
                        bytes: i64::from_le_bytes(rest[12..20].try_into().unwrap()),
                        relaying,
                    }),
                    share,
                })
            }
            _ => None,
        }
    }
}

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
    /// Marca el asistente como hecho (`setup_done`). Sin argumentos.
    pub const SETUP_DONE: &str = "unbound.settings.setupDone";
    /// Abre la app de mensajes locales. Sin argumentos.
    pub const OPEN_MESH: &str = "unbound.mesh.open";
    /// `importConfig(paquete)`: los argumentos son el paquete; resultado
    /// `código:i32`.
    pub const IMPORT_CONFIG: &str = "unbound.tunnel.importConfig";
    /// `getTorBridgeState()` y `getTorBridges()`: `plan:i32 cuántos:i32
    /// propios:UTF-8`.
    pub const BRIDGES: &str = "unbound.tunnel.bridges";
    /// `setTorBridges(líneas)`: argumentos UTF-8; resultado `motivo:i32
    /// línea:i32`.
    pub const SET_BRIDGES: &str = "unbound.tunnel.setBridges";
    /// `clearTorBridges()`: resultado `código:i32`.
    pub const CLEAR_BRIDGES: &str = "unbound.tunnel.clearBridges";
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
    /// Fuente [`SETUP_SOURCE`].
    Setup(PlatformEvent),
    /// Opción del asistente.
    Choose(i32),
    /// «Continuar» en el asistente.
    Continue,
    /// Respuesta de abrir el consentimiento.
    ConsentOpened(CallResult),
    /// Resultado de una pantalla abierta ([`platform::ACTIVITY_RESULT`]).
    ActivityResult(PlatformEvent),
    /// Respuesta del `setMode` del asistente.
    SetupModeSet(CallResult),
    /// Fuente [`MESH_SOURCE`].
    Mesh(PlatformEvent),
    /// Tamaño de la cola formateado por Android ([`platform::FORMAT`]).
    Formatted(PlatformEvent),
    /// «Abrir mensajes locales».
    OpenMesh,
    /// Puentes leídos del servicio.
    Bridges(CallResult),
    /// «Añadir puentes» o «Cambiar puentes».
    OpenBridges,
    /// Texto del campo de los puentes.
    BridgesText(String),
    SaveBridges,
    BridgesSaved(CallResult),
    /// «Dejar de usar puentes», antes de confirmarlo.
    AskClearBridges,
    /// «Cancelar» en ese diálogo.
    KeepBridges,
    /// Confirmado.
    ClearBridges,
    BridgesCleared(CallResult),
    /// «Cancelar» o atrás en la pantalla de los puentes.
    CloseBridges,
    /// Salida por la malla leída del túnel en la vinculación `epoch`.
    MeshEgressRead {
        epoch: u32,
        result: CallResult,
    },
    /// Interruptor «Sin red, salir a Tor por un contacto».
    ToggleMeshEgress(bool),
    /// Respuesta de `setMeshEgress`.
    MeshEgressSet(CallResult),
    /// Interruptor «Compartir mi conexión».
    ToggleShare(bool),
    /// «Compartir» en el diálogo.
    ConfirmShare,
    /// «Cancelar», atrás o un toque fuera del diálogo.
    CancelShare,
    /// Respuesta de `allowEgress`, con lo pedido.
    ShareSet {
        on: bool,
        result: CallResult,
    },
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
    /// Asistente hecho; `None` hasta que lo diga la fuente.
    pub setup_done: Option<bool>,
    /// Modo elegido en el asistente. Se guarda.
    pub choice: i32,
    /// El consentimiento está abierto: otro toque no abre un segundo.
    pub consenting: bool,
    /// Cambios de modo pedidos por el asistente (diagnóstico y pruebas).
    pub setup_requests: u32,
    /// Resumen de la malla; `None` hasta el primer dato.
    pub mesh: Option<MeshInfo>,
    /// Tamaño de la cola pedido a [`platform::FORMAT`] y su texto.
    pub mesh_size: Option<(i64, Option<String>)>,
    /// Puentes según el servicio; `None` hasta que conteste.
    pub bridges: Option<Bridges>,
    /// Pantalla de los puentes abierta. Se guarda.
    pub bridge_edit: Option<Edit>,
    /// Salida por la malla según el túnel y la vinculación en que se leyó;
    /// `None` hasta que conteste (o con un túnel que no la tiene).
    pub mesh_egress: Option<(u32, bool)>,
    /// `setMeshEgress` sin contestar: otro toque no manda otro.
    pub mesh_egress_busy: bool,
    /// Diálogo de compartir abierto.
    pub share_confirming: bool,
    /// `allowEgress` sin contestar.
    pub share_busy: bool,
    /// Peticiones a los servicios por los interruptores (diagnóstico y pruebas).
    pub egress_requests: u32,
}

/// Estado guardado: `2 diálogo:u8 modo:i32 elección:u8` (versión 1:
/// `1 modo:i32` con un diálogo abierto). Con la pantalla de los puentes
/// abierta, versión 3: lo mismo y detrás [`Edit::encode`].
fn encode_saved(pending: Option<i32>, choice: i32, edit: Option<&Edit>) -> Option<Vec<u8>> {
    // Sin diálogo y con la elección por omisión no hay nada que guardar.
    if pending.is_none() && choice == status::MODE_TOR && edit.is_none() {
        return None;
    }
    let version = if edit.is_some() { 3 } else { 2 };
    let mut v = vec![version, u8::from(pending.is_some())];
    v.extend_from_slice(&pending.unwrap_or(0).to_le_bytes());
    v.push(choice as u8);
    if let Some(e) = edit {
        e.encode(&mut v);
    }
    Some(v)
}

/// La pantalla de los puentes de un estado versión 3 y el resto como versión 2.
fn split_saved(b: Option<&[u8]>) -> (Option<Vec<u8>>, Option<Edit>) {
    match b {
        Some([3, rest @ ..]) if rest.len() >= 6 => {
            let mut v2 = vec![2];
            v2.extend_from_slice(&rest[..6]);
            (Some(v2), Edit::decode(&rest[6..]))
        }
        _ => (b.map(<[u8]>::to_vec), None),
    }
}

fn decode_saved(b: Option<&[u8]>) -> (Option<i32>, i32) {
    let valid = |m: i32| MODES.iter().any(|(x, _)| *x == m);
    let choice_ok = |c: i32| SETUP_MODES.iter().any(|(x, _, _)| *x == c);
    match b {
        Some([1, a, b, c, d]) => {
            let m = i32::from_le_bytes([*a, *b, *c, *d]);
            (valid(m).then_some(m), status::MODE_TOR)
        }
        Some([2, open @ (0 | 1), a, b, c, d, choice]) => {
            let m = i32::from_le_bytes([*a, *b, *c, *d]);
            let ch = i32::from(*choice);
            (
                (*open == 1 && valid(m)).then_some(m),
                if choice_ok(ch) { ch } else { status::MODE_TOR },
            )
        }
        _ => (None, status::MODE_TOR),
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

    /// Vinculación vigente con el túnel, si hay una verificada.
    fn verified_epoch(&self) -> Option<u32> {
        match &self.link {
            Link::Verified { epoch, .. } => Some(*epoch),
            _ => None,
        }
    }

    /// Salida por la malla según el servicio de malla.
    pub fn share(&self) -> Option<&egress::Share> {
        self.mesh.as_ref().and_then(|m| m.share.as_ref())
    }

    /// Lo que muestran los interruptores de la salida por la malla.
    fn egress_view(&self) -> egress::View<'_> {
        let epoch = self.verified_epoch();
        let use_mesh = match (self.mesh_egress, epoch) {
            (Some((e, on)), Some(now)) if e == now => Some(on),
            _ => None,
        };
        egress::View {
            use_mesh,
            use_enabled: use_mesh.is_some() && !self.mesh_egress_busy,
            share: self.share(),
            share_enabled: self.share().is_some() && !self.share_busy,
            confirming: self.share_confirming && self.share().is_some(),
        }
    }

    fn request_share(&mut self, on: bool, ctx: &mut Ctx<Msg>) {
        self.share_busy = true;
        self.egress_requests += 1;
        ctx.call(
            egress::action::SHARE,
            egress::share_args(on),
            move |result| Some(Msg::ShareSet { on, result }),
        );
    }

    /// Línea del resumen de la malla, como `MeshSection`.
    pub fn mesh_line(&self) -> String {
        match (&self.mesh, &self.mesh_size) {
            (
                Some(MeshInfo {
                    counts: Some(c), ..
                }),
                Some((b, Some(size))),
            ) if *b == c.bytes => mesh_summary(c, size),
            _ => MESH_UNAVAILABLE.to_string(),
        }
    }

    /// Vuelve a leer los puentes del servicio.
    fn read_bridges(&self, ctx: &mut Ctx<Msg>) {
        ctx.call(action::BRIDGES, Vec::new(), |r| Some(Msg::Bridges(r)));
    }

    /// Causa del bloqueo que tiene que ver con los puentes.
    fn bridge_cause(&self) -> Option<&str> {
        match &self.link {
            Link::Verified { status, .. } if status.cause.starts_with("bridges-") => {
                Some(&status.cause)
            }
            _ => None,
        }
    }

    /// Termina el asistente, como `SetupActivity.apply`.
    fn finish_setup(&mut self, ctx: &mut Ctx<Msg>) {
        self.setup_done = Some(true);
        ctx.call(action::SETUP_DONE, Vec::new(), |_| Some(Msg::Done));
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
        // Nada verificado sobrevive a la recreación; el diálogo y la
        // elección del asistente sí.
        let (saved, bridge_edit) = split_saved(saved);
        let (pending, choice) = decode_saved(saved.as_deref());
        Settings {
            link: Link::Waiting,
            floor: 0,
            stale: 0,
            pending,
            device_key: None,
            key_requested: None,
            mode_requests: 0,
            picking: false,
            imports: 0,
            setup_done: None,
            choice,
            consenting: false,
            setup_requests: 0,
            mesh: None,
            mesh_size: None,
            bridges: None,
            bridge_edit,
            mesh_egress: None,
            mesh_egress_busy: false,
            share_confirming: false,
            share_busy: false,
            egress_requests: 0,
        }
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Platform(ev) => {
                let before = self.bridge_cause().map(str::to_string);
                self.apply(ev);
                // Un bloqueo por los puentes cambia lo que dice su sección.
                let changed = self.bridge_cause().map(str::to_string) != before;
                // Como la app Java al conectar: la clave se lee en cada
                // vinculación nueva.
                if let Link::Verified { epoch, .. } = self.link
                    && self.key_requested != Some(epoch)
                {
                    self.key_requested = Some(epoch);
                    ctx.call(action::DEVICE_KEY, Vec::new(), move |result| {
                        Some(Msg::DeviceKey { epoch, result })
                    });
                    ctx.call(egress::action::USE, Vec::new(), move |result| {
                        Some(Msg::MeshEgressRead { epoch, result })
                    });
                    self.read_bridges(ctx);
                } else if changed {
                    self.read_bridges(ctx);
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
                            RESULT_OK => {
                                // El paquete puede traer o quitar puentes.
                                self.read_bridges(ctx);
                                IMPORT_OK
                            }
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
            Msg::Setup(PlatformEvent::Data(b)) => {
                if let [1, d @ (0 | 1)] = b.as_slice() {
                    // Hecho no se deshace aunque llegue tarde un «no».
                    if self.setup_done != Some(true) {
                        self.setup_done = Some(*d == 1);
                    }
                }
            }
            Msg::Setup(PlatformEvent::Lost) => {}
            Msg::Choose(mode) => {
                if SETUP_MODES.iter().any(|(m, _, _)| *m == mode) {
                    self.choice = mode;
                }
            }
            Msg::Continue => {
                if !self.consenting {
                    self.consenting = true;
                    ctx.call(platform::LAUNCH, platform::launch(LAUNCH_CONSENT), |r| {
                        Some(Msg::ConsentOpened(r))
                    });
                }
            }
            Msg::ConsentOpened(r) => {
                // Sin túnel que lo atienda (ActivityNotFoundException).
                if !matches!(r, CallResult::Ok(_)) {
                    self.consenting = false;
                    toast(ctx, TUNNEL_MISSING, true);
                }
            }
            Msg::ActivityResult(PlatformEvent::Data(b)) => {
                if let Some(r) = platform::ActivityResult::decode(&b)
                    && r.name == LAUNCH_CONSENT
                {
                    self.consenting = false;
                    if r.ok() {
                        self.setup_requests += 1;
                        ctx.call(action::SET_MODE, vec![self.choice as u8], |r| {
                            Some(Msg::SetupModeSet(r))
                        });
                    } else {
                        toast(ctx, NEEDS_CONSENT, true);
                    }
                }
            }
            Msg::ActivityResult(PlatformEvent::Lost) => {}
            Msg::SetupModeSet(r) => match r {
                CallResult::Ok(b) if b.len() == 4 => {
                    match i32::from_le_bytes([b[0], b[1], b[2], b[3]]) {
                        RESULT_NEEDS_CONSENT => toast(ctx, NEEDS_CONSENT, true),
                        RESULT_NOT_CONFIGURED => {
                            toast(ctx, NOT_CONFIGURED, true);
                            self.finish_setup(ctx);
                        }
                        _ => self.finish_setup(ctx),
                    }
                }
                _ => toast(ctx, TUNNEL_MISSING, true),
            },
            Msg::Mesh(PlatformEvent::Data(b)) => {
                if let Some(info) = MeshInfo::decode(&b) {
                    let bytes = info.counts.as_ref().map(|c| c.bytes);
                    if self.mesh_size.as_ref().map(|(b, _)| *b) != bytes {
                        self.mesh_size = bytes.map(|b| (b, None));
                    }
                    self.mesh = Some(info);
                }
            }
            Msg::Mesh(PlatformEvent::Lost) => {
                if let Some(m) = &mut self.mesh {
                    m.counts = None;
                    m.share = None;
                }
            }
            Msg::Formatted(PlatformEvent::Data(b)) => {
                if let (Some((_, text)), Some(t)) =
                    (&mut self.mesh_size, platform::decode_formats(&b))
                    && let [one] = t.as_slice()
                {
                    *text = Some(one.clone());
                }
            }
            Msg::Formatted(PlatformEvent::Lost) => {}
            Msg::OpenMesh => {
                if self.mesh.as_ref().is_some_and(|m| m.launchable) {
                    ctx.call(action::OPEN_MESH, Vec::new(), |_| Some(Msg::Done));
                }
            }
            Msg::Bridges(r) => {
                self.bridges = match r {
                    CallResult::Ok(b) => Bridges::decode(&b),
                    _ => None,
                };
                if let (Some(b), Some(e)) = (&self.bridges, &mut self.bridge_edit)
                    && !e.touched
                {
                    e.text = b.own.clone();
                }
            }
            Msg::OpenBridges => {
                if self.bridge_edit.is_none() {
                    self.bridge_edit = Some(Edit {
                        text: self
                            .bridges
                            .as_ref()
                            .map_or(String::new(), |b| b.own.clone()),
                        ..Edit::default()
                    });
                }
            }
            Msg::BridgesText(t) => {
                if let Some(e) = &mut self.bridge_edit {
                    e.text = t;
                    e.touched = true;
                }
            }
            Msg::SaveBridges => {
                if let Some(e) = &mut self.bridge_edit
                    && !e.busy
                {
                    e.error = None;
                    if e.text.len() > bridges::MAX_BYTES {
                        e.error = Some((bridges::REASON_TOO_LONG, 0));
                    } else {
                        e.busy = true;
                        ctx.call(action::SET_BRIDGES, e.text.clone().into_bytes(), |r| {
                            Some(Msg::BridgesSaved(r))
                        });
                    }
                }
            }
            Msg::BridgesSaved(r) => {
                let answer = match r {
                    CallResult::Ok(b) if b.len() == 8 => Some((
                        i32::from_le_bytes(b[..4].try_into().unwrap()),
                        i32::from_le_bytes(b[4..].try_into().unwrap()),
                    )),
                    _ => None,
                };
                match answer {
                    Some((bridges::REASON_OK, _)) => {
                        self.bridge_edit = None;
                        toast(ctx, bridges::SAVED, true);
                        self.read_bridges(ctx);
                    }
                    _ => {
                        if let Some(e) = &mut self.bridge_edit {
                            e.busy = false;
                            e.error = answer;
                        }
                        if answer.is_none() {
                            toast(ctx, TUNNEL_MISSING, true);
                        }
                    }
                }
            }
            Msg::AskClearBridges => {
                if let Some(e) = &mut self.bridge_edit
                    && !e.busy
                {
                    e.clearing = true;
                }
            }
            Msg::KeepBridges => {
                if let Some(e) = &mut self.bridge_edit {
                    e.clearing = false;
                }
            }
            Msg::ClearBridges => {
                // Como el cambio de modo: una confirmación, una petición.
                if let Some(e) = &mut self.bridge_edit
                    && std::mem::take(&mut e.clearing)
                {
                    e.busy = true;
                    ctx.call(action::CLEAR_BRIDGES, Vec::new(), |r| {
                        Some(Msg::BridgesCleared(r))
                    });
                }
            }
            Msg::BridgesCleared(r) => {
                match r {
                    CallResult::Ok(b) if b == RESULT_OK.to_le_bytes() => {
                        self.bridge_edit = None;
                        toast(ctx, bridges::CLEARED, true);
                        self.read_bridges(ctx);
                        return;
                    }
                    CallResult::Ok(_) => {
                        if let Some(e) = &mut self.bridge_edit {
                            e.error = Some((bridges::REASON_STORAGE, 0));
                        }
                    }
                    _ => toast(ctx, TUNNEL_MISSING, true),
                }
                if let Some(e) = &mut self.bridge_edit {
                    e.busy = false;
                }
            }
            Msg::CloseBridges => self.bridge_edit = None,
            Msg::MeshEgressRead { epoch, result } => {
                if self.key_requested == Some(epoch) {
                    self.mesh_egress = match result {
                        CallResult::Ok(b) if matches!(b.as_slice(), [0 | 1]) => {
                            Some((epoch, b[0] == 1))
                        }
                        // Un túnel anterior a la salida por la malla.
                        _ => None,
                    };
                }
            }
            Msg::ToggleMeshEgress(on) => {
                if let (Some(epoch), Some((e, now))) = (self.verified_epoch(), self.mesh_egress)
                    && e == epoch
                    && now != on
                    && !self.mesh_egress_busy
                {
                    self.mesh_egress_busy = true;
                    self.egress_requests += 1;
                    ctx.call(egress::action::SET_USE, vec![u8::from(on)], |r| {
                        Some(Msg::MeshEgressSet(r))
                    });
                }
            }
            Msg::MeshEgressSet(r) => {
                self.mesh_egress_busy = false;
                match (r, self.verified_epoch()) {
                    (CallResult::Ok(b), Some(epoch)) if matches!(b.as_slice(), [0 | 1]) => {
                        self.mesh_egress = Some((epoch, b[0] == 1));
                    }
                    (CallResult::Ok(b), None) if matches!(b.as_slice(), [0 | 1]) => {}
                    _ => toast(ctx, TUNNEL_MISSING, true),
                }
            }
            Msg::ToggleShare(on) => {
                let active = self.share().map(|s| s.active);
                if active.is_none() || active == Some(on) || self.share_busy {
                    return;
                }
                if on {
                    // Gasta datos y batería de quien comparte: primero se avisa.
                    self.share_confirming = true;
                } else {
                    self.request_share(false, ctx);
                }
            }
            Msg::ConfirmShare => {
                // Una confirmación, una petición.
                if std::mem::take(&mut self.share_confirming) && self.share().is_some() {
                    self.request_share(true, ctx);
                }
            }
            Msg::CancelShare => self.share_confirming = false,
            Msg::ShareSet { on, result } => {
                self.share_busy = false;
                match result {
                    CallResult::Ok(_) => {
                        // Hasta la siguiente lectura, lo pedido (con la cuota entera).
                        if let Some(s) = self.mesh.as_mut().and_then(|m| m.share.as_mut()) {
                            s.active = on;
                            s.used = 0;
                            if on {
                                s.quota = egress::QUOTA;
                            }
                        }
                    }
                    _ => toast(ctx, egress::MESH_MISSING, true),
                }
            }
            Msg::Done => {}
        }
    }

    fn back(&self) -> Option<Msg> {
        self.bridge_edit.as_ref().map(|_| Msg::CloseBridges)
    }

    fn save(&self) -> Option<Vec<u8>> {
        encode_saved(self.pending, self.choice, self.bridge_edit.as_ref())
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        if let (Some(edit), Some(_)) = (&self.bridge_edit, self.setup_done) {
            bridges::screen(ui, edit, self.bridges.as_ref());
            return;
        }
        match self.setup_done {
            Some(true) => self.main_view(ui),
            Some(false) => self.setup_view(ui),
            // Un instante, hasta que el anfitrión lo diga.
            None => {
                ui.column("screen", |_| {})
                    .modifier(Modifier::new().fill_max_size());
            }
        }
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        let mut subs = vec![
            Subscription::platform("tunnel", SOURCE, Vec::new(), |ev| Some(Msg::Platform(ev))),
            // Siempre abierta: el documento puede llegar sin nada verificado
            // (tras la muerte del proceso, antes de la primera instantánea).
            Subscription::platform("document", platform::DOCUMENT, Vec::new(), |ev| {
                Some(Msg::Document(ev))
            }),
            Subscription::platform("setup", SETUP_SOURCE, Vec::new(), |ev| Some(Msg::Setup(ev))),
            // Siempre abierta: el resultado del consentimiento puede llegar
            // tras la muerte del proceso.
            Subscription::platform("result", platform::ACTIVITY_RESULT, Vec::new(), |ev| {
                Some(Msg::ActivityResult(ev))
            }),
        ];
        if self.setup_done == Some(true) {
            subs.push(Subscription::platform(
                "mesh",
                MESH_SOURCE,
                Vec::new(),
                |ev| Some(Msg::Mesh(ev)),
            ));
            if let Some((bytes, _)) = self.mesh_size {
                subs.push(Subscription::platform(
                    "formats",
                    platform::FORMAT,
                    platform::formats(&[Format::ShortFileSize(bytes)]),
                    |ev| Some(Msg::Formatted(ev)),
                ));
            }
        }
        subs
    }
}

impl Settings {
    fn setup_view(&self, ui: &mut Ui<Msg>) {
        ui.vertical_scroll("setup", |ui| {
            ui.text("setup-title", SETUP_TITLE)
                .style(TextStyle::Headline)
                .heading()
                .test_tag("setup-title");
            ui.text("setup-intro", SETUP_INTRO)
                .modifier(Modifier::new().padding_each(0.0, 12.0, 0.0, 0.0))
                .test_tag("setup-intro");
            ui.text("setup-choose", SETUP_CHOOSE)
                .style(TextStyle::Title)
                .heading()
                .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0))
                .test_tag("setup-choose");
            ui.column("setup-modes", |ui| {
                for (mode, tag, desc) in SETUP_MODES {
                    ui.radio(
                        tag,
                        status::mode_name(mode),
                        self.choice == mode,
                        Msg::Choose(mode),
                    )
                    .modifier(Modifier::new().fill_max_width().height(56.0))
                    .test_tag(tag);
                    // Debajo de la etiqueta, como el TextView con
                    // paddingStart de la app Java.
                    let dtag = format!("{tag}-desc");
                    ui.text(dtag.clone(), desc)
                        .style(TextStyle::BodySmall)
                        .modifier(Modifier::new().padding_each(48.0, 0.0, 0.0, 8.0))
                        .test_tag(dtag);
                }
            })
            .selectable_group()
            .test_tag("setup-modes");
            if let Some(b) = &self.bridges
                && b.plan != bridges::PLAN_DIRECT
            {
                ui.text("bridges-summary", b.summary())
                    .modifier(Modifier::new().padding_each(0.0, 8.0, 0.0, 0.0))
                    .test_tag("bridges-summary");
            }
            let label = match &self.bridges {
                Some(b) if b.plan != bridges::PLAN_DIRECT => bridges::CHANGE,
                _ => bridges::SETUP_ADD,
            };
            ui.button("bridges-open", label, Msg::OpenBridges)
                .text_button()
                .test_tag("bridges-open");
            ui.text("setup-limits", SETUP_LIMITS)
                .modifier(Modifier::new().padding_each(0.0, 16.0, 0.0, 0.0))
                .test_tag("setup-limits");
            ui.button("setup-continue", SETUP_CONTINUE, Msg::Continue)
                .modifier(
                    Modifier::new()
                        .fill_max_width()
                        .padding_each(0.0, 24.0, 0.0, 0.0),
                )
                .test_tag("setup-continue");
        })
        .modifier(Modifier::new().fill_max_size().padding(24.0));
    }

    fn main_view(&self, ui: &mut Ui<Msg>) {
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
                    bridges::section(ui, self.bridges.as_ref());
                    ui.text("key-title", DEVICE_KEY)
                        .style(TextStyle::Title)
                        .heading()
                        .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
                    ui.text("device-key", self.shown_key())
                        .on_click(Msg::CopyKey)
                        .test_tag("device-key");
                }
            }
            // Malla local: independiente del túnel, como en la app Java.
            ui.text("mesh-title", MESH_TITLE)
                .style(TextStyle::Title)
                .heading()
                .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
            ui.text("mesh-summary", self.mesh_line())
                .test_tag("mesh-summary");
            ui.button("mesh-open", MESH_OPEN, Msg::OpenMesh)
                .enabled(self.mesh.as_ref().is_some_and(|m| m.launchable))
                .test_tag("mesh-open");
            egress::section(ui, &self.egress_view());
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
        let (mut rt, host) = start_setup(saved);
        // Asistente ya hecho: la pantalla principal.
        let setup = sub_id(&host, SETUP_SOURCE);
        rt.platform_event(setup, PlatformEvent::Data(vec![1, 1]));
        let id = host
            .borrow()
            .subs
            .iter()
            .find(|s| s.1 == SOURCE)
            .expect("suscripción al túnel")
            .0;
        (rt, id, host)
    }

    /// Arranca sin que el anfitrión haya dicho nada del asistente.
    fn start_setup(saved: Option<&[u8]>) -> (Runtime<Settings>, Rc<RefCell<Host>>) {
        let host = Rc::new(RefCell::new(Host::default()));
        let rt = Runtime::new(
            saved,
            Box::new(Sink(host.clone())),
            Arc::new(NoExec),
            Arc::new(|| {}),
        );
        (rt, host)
    }

    /// Última suscripción abierta a `source`.
    fn sub_id(host: &Rc<RefCell<Host>>, source: &str) -> u64 {
        host.borrow()
            .subs
            .iter()
            .rev()
            .find(|s| s.1 == source)
            .unwrap_or_else(|| panic!("suscripción a {source}"))
            .0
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

    // ---------------------------------------------------------------- APP-8

    fn int(v: i32) -> CallResult {
        CallResult::Ok(v.to_le_bytes().to_vec())
    }

    fn result(rt: &mut Runtime<Settings>, host: &Rc<RefCell<Host>>, name: &str, code: i32) {
        let mut b = vec![1];
        b.extend_from_slice(&code.to_le_bytes());
        b.extend_from_slice(name.as_bytes());
        let id = sub_id(host, platform::ACTIVITY_RESULT);
        rt.platform_event(id, PlatformEvent::Data(b));
    }

    fn toasts(host: &Rc<RefCell<Host>>) -> Vec<String> {
        calls(host, platform::TOAST)
            .into_iter()
            .map(|(_, b)| String::from_utf8(b[1..].to_vec()).unwrap())
            .collect()
    }

    fn wizard() -> (Runtime<Settings>, Rc<RefCell<Host>>) {
        let (mut rt, host) = start_setup(None);
        let setup = sub_id(&host, SETUP_SOURCE);
        rt.platform_event(setup, PlatformEvent::Data(vec![1, 0]));
        (rt, host)
    }

    fn checked(rt: &Runtime<Settings>, tag: &str) -> bool {
        let id = rt.tree().find_by_tag(tag).expect(tag);
        rt.tree().props(id).unwrap().checked
    }

    #[test]
    fn nothing_is_shown_until_the_host_says_whether_setup_was_done() {
        let (rt, _host) = start_setup(None);
        assert!(rt.tree().find_by_tag("state").is_none());
        assert!(rt.tree().find_by_tag("setup-title").is_none());
    }

    #[test]
    fn first_run_shows_the_wizard_with_tor_preselected() {
        let (rt, host) = wizard();
        assert_eq!(shown(&rt, "setup-title").as_deref(), Some(SETUP_TITLE));
        assert_eq!(shown(&rt, "setup-intro").as_deref(), Some(SETUP_INTRO));
        assert_eq!(shown(&rt, "setup-choose").as_deref(), Some(SETUP_CHOOSE));
        assert_eq!(shown(&rt, "setup-limits").as_deref(), Some(SETUP_LIMITS));
        assert_eq!(
            shown(&rt, "setup-continue").as_deref(),
            Some(SETUP_CONTINUE)
        );
        for (mode, tag, desc) in SETUP_MODES {
            assert_eq!(shown(&rt, tag).as_deref(), Some(mode_name(mode)));
            assert_eq!(shown(&rt, &format!("{tag}-desc")).as_deref(), Some(desc));
        }
        assert!(checked(&rt, "setup-tor"));
        assert!(!checked(&rt, "setup-vpn"));
        assert!(!checked(&rt, "setup-local"));
        assert!(rt.tree().find_by_tag("mode-block").is_none());
        assert!(rt.tree().find_by_tag("state").is_none());
        // Nada se pide al túnel ni a la malla mientras tanto.
        assert!(host.borrow().calls.is_empty());
        assert!(!host.borrow().subs.iter().any(|s| s.1 == MESH_SOURCE));
    }

    #[test]
    fn continue_asks_consent_once_then_sets_the_chosen_mode_once() {
        let (mut rt, host) = wizard();
        tap(&mut rt, "setup-vpn");
        assert!(checked(&rt, "setup-vpn") && !checked(&rt, "setup-tor"));
        tap(&mut rt, "setup-continue");
        tap(&mut rt, "setup-continue");
        let launches = calls(&host, platform::LAUNCH);
        assert_eq!(
            launches.len(),
            1,
            "un toque doble abre un solo consentimiento"
        );
        assert_eq!(launches[0].1, platform::launch(LAUNCH_CONSENT));
        rt.call_result(launches[0].0, CallResult::Ok(Vec::new()));
        assert!(calls(&host, action::SET_MODE).is_empty());

        result(&mut rt, &host, LAUNCH_CONSENT, platform::RESULT_OK);
        let set = calls(&host, action::SET_MODE);
        assert_eq!(set.len(), 1);
        assert_eq!(set[0].1, vec![MODE_VPN as u8]);
        assert!(
            rt.tree().find_by_tag("setup-title").is_some(),
            "espera la respuesta"
        );

        rt.call_result(set[0].0, int(RESULT_NOT_CONFIGURED));
        assert_eq!(toasts(&host), vec![NOT_CONFIGURED.to_string()]);
        assert_eq!(calls(&host, action::SETUP_DONE).len(), 1);
        assert!(rt.tree().find_by_tag("setup-title").is_none());
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        // Ahora sí, la malla.
        assert!(host.borrow().subs.iter().any(|s| s.1 == MESH_SOURCE));
    }

    #[test]
    fn denied_consent_or_missing_tunnel_keep_the_wizard() {
        let (mut rt, host) = wizard();
        tap(&mut rt, "setup-continue");
        let l = calls(&host, platform::LAUNCH);
        rt.call_result(l[0].0, CallResult::Ok(Vec::new()));
        result(&mut rt, &host, LAUNCH_CONSENT, platform::RESULT_CANCELED);
        assert_eq!(toasts(&host), vec![NEEDS_CONSENT.to_string()]);
        assert!(calls(&host, action::SET_MODE).is_empty());

        // Otro nombre no es nuestro.
        result(&mut rt, &host, "otro", platform::RESULT_OK);
        assert!(calls(&host, action::SET_MODE).is_empty());

        // Sin túnel que abra el consentimiento.
        tap(&mut rt, "setup-continue");
        let l = calls(&host, platform::LAUNCH);
        assert_eq!(l.len(), 2);
        rt.call_result(l[1].0, CallResult::Unavailable);
        assert_eq!(
            toasts(&host).last().map(String::as_str),
            Some(TUNNEL_MISSING)
        );

        // Concedido, pero el túnel no contesta o sigue sin consentimiento.
        tap(&mut rt, "setup-continue");
        let l = calls(&host, platform::LAUNCH);
        rt.call_result(l[2].0, CallResult::Ok(Vec::new()));
        result(&mut rt, &host, LAUNCH_CONSENT, platform::RESULT_OK);
        let set = calls(&host, action::SET_MODE);
        rt.call_result(set[0].0, CallResult::Unavailable);
        assert_eq!(
            toasts(&host).last().map(String::as_str),
            Some(TUNNEL_MISSING)
        );
        tap(&mut rt, "setup-continue");
        let l = calls(&host, platform::LAUNCH);
        rt.call_result(l[3].0, CallResult::Ok(Vec::new()));
        result(&mut rt, &host, LAUNCH_CONSENT, platform::RESULT_OK);
        let set = calls(&host, action::SET_MODE);
        rt.call_result(set[1].0, int(RESULT_NEEDS_CONSENT));
        assert_eq!(
            toasts(&host).last().map(String::as_str),
            Some(NEEDS_CONSENT)
        );
        assert!(calls(&host, action::SETUP_DONE).is_empty());
        assert!(rt.tree().find_by_tag("setup-title").is_some());
    }

    #[test]
    fn ok_finishes_without_a_toast() {
        let (mut rt, host) = wizard();
        tap(&mut rt, "setup-continue");
        let l = calls(&host, platform::LAUNCH);
        rt.call_result(l[0].0, CallResult::Ok(Vec::new()));
        result(&mut rt, &host, LAUNCH_CONSENT, platform::RESULT_OK);
        let set = calls(&host, action::SET_MODE);
        assert_eq!(set[0].1, vec![MODE_TOR as u8]);
        rt.call_result(set[0].0, int(RESULT_OK));
        assert!(toasts(&host).is_empty());
        assert_eq!(calls(&host, action::SETUP_DONE).len(), 1);
        // Un «no» atrasado no vuelve a abrir el asistente.
        let setup = sub_id(&host, SETUP_SOURCE);
        rt.platform_event(setup, PlatformEvent::Data(vec![1, 0]));
        assert!(rt.tree().find_by_tag("setup-title").is_none());
    }

    /// La app Java vuelve a Tor si el proceso muere con el consentimiento
    /// delante (`chosenMode` no se guarda); aquí la elección sobrevive.
    #[test]
    fn the_choice_survives_recreation_and_process_death() {
        let (mut rt, host) = wizard();
        tap(&mut rt, "setup-local");
        tap(&mut rt, "setup-continue");
        let saved = rt.save().expect("estado");
        drop((rt, host));
        let (mut rt, host) = start_setup(Some(&saved));
        let setup = sub_id(&host, SETUP_SOURCE);
        rt.platform_event(setup, PlatformEvent::Data(vec![1, 0]));
        assert!(checked(&rt, "setup-local"));
        // El resultado llega al proceso nuevo.
        result(&mut rt, &host, LAUNCH_CONSENT, platform::RESULT_OK);
        assert_eq!(calls(&host, action::SET_MODE)[0].1, vec![MODE_LOCAL as u8]);
    }

    #[test]
    fn saved_state_of_version_one_still_restores_the_dialog() {
        let mut v1 = vec![1];
        v1.extend_from_slice(&MODE_VPN.to_le_bytes());
        assert_eq!(decode_saved(Some(&v1)), (Some(MODE_VPN), MODE_TOR));
        assert_eq!(decode_saved(Some(&[2, 0, 0, 0, 0, 0, 9])), (None, MODE_TOR));
        assert_eq!(
            decode_saved(encode_saved(Some(MODE_BLOCK), MODE_LOCAL, None).as_deref()),
            (Some(MODE_BLOCK), MODE_LOCAL)
        );
        assert_eq!(decode_saved(Some(&[3])), (None, MODE_TOR));
    }

    #[test]
    fn the_wizard_is_a_selectable_group_with_headings() {
        let (rt, _host) = wizard();
        let tree = rt.tree();
        let modes = tree.find_by_tag("setup-modes").unwrap();
        assert!(tree.props(modes).unwrap().selectable_group);
        for t in ["setup-title", "setup-choose"] {
            assert!(
                tree.props(tree.find_by_tag(t).unwrap()).unwrap().heading,
                "{t}"
            );
        }
    }

    // Malla local.

    fn mesh_bytes(launchable: bool, c: Option<(u32, u32, u32, i64, bool)>) -> Vec<u8> {
        let mut b = vec![1, u8::from(launchable)];
        match c {
            None => b.push(0),
            Some((contacts, own, relay, bytes, relaying)) => {
                b.push(1);
                for v in [contacts, own, relay] {
                    b.extend_from_slice(&v.to_le_bytes());
                }
                b.extend_from_slice(&bytes.to_le_bytes());
                b.push(u8::from(relaying));
            }
        }
        b
    }

    fn formatted(text: &str) -> Vec<u8> {
        let mut b = vec![1, 1, 0];
        b.extend_from_slice(&(text.len() as u16).to_le_bytes());
        b.extend_from_slice(text.as_bytes());
        b
    }

    #[test]
    fn mesh_section_follows_mesh_section_java() {
        let (mut rt, _sub, host) = start_with(None);
        assert_eq!(
            shown(&rt, "mesh-summary").as_deref(),
            Some(MESH_UNAVAILABLE)
        );
        let open = rt.tree().find_by_tag("mesh-open").unwrap();
        assert!(!rt.tree().props(open).unwrap().enabled);

        let mesh = sub_id(&host, MESH_SOURCE);
        rt.platform_event(
            mesh,
            PlatformEvent::Data(mesh_bytes(true, Some((2, 3, 1, 2048, true)))),
        );
        // Sin el tamaño de Android todavía no se afirma nada.
        assert_eq!(
            shown(&rt, "mesh-summary").as_deref(),
            Some(MESH_UNAVAILABLE)
        );
        let fmt = sub_id(&host, platform::FORMAT);
        assert_eq!(
            host.borrow()
                .subs
                .iter()
                .filter(|s| s.1 == platform::FORMAT)
                .count(),
            1
        );
        rt.platform_event(fmt, PlatformEvent::Data(formatted("2,0 kB")));
        assert_eq!(
            shown(&rt, "mesh-summary").as_deref(),
            Some(
                "2 contactos verificados. Cola: 3 propios, 1 de otros (2,0 kB). Reenvío para otros: activado."
            )
        );
        let open = rt.tree().find_by_tag("mesh-open").unwrap();
        assert!(rt.tree().props(open).unwrap().enabled);
        tap(&mut rt, "mesh-open");
        assert_eq!(calls(&host, action::OPEN_MESH).len(), 1);

        // Servicio perdido.
        rt.platform_event(mesh, PlatformEvent::Data(mesh_bytes(true, None)));
        assert_eq!(
            shown(&rt, "mesh-summary").as_deref(),
            Some(MESH_UNAVAILABLE)
        );
        // Sin app de mensajes: el botón no hace nada.
        rt.platform_event(mesh, PlatformEvent::Data(mesh_bytes(false, None)));
        tap(&mut rt, "mesh-open");
        assert_eq!(calls(&host, action::OPEN_MESH).len(), 1);
    }

    #[test]
    fn mesh_decode_rejects_garbage() {
        assert_eq!(MeshInfo::decode(&[1, 2, 0]), None);
        assert_eq!(MeshInfo::decode(&[2, 1, 0]), None);
        assert_eq!(MeshInfo::decode(&[1, 1, 1, 0]), None);
        let mut b = mesh_bytes(true, Some((1, 1, 1, 1, true)));
        *b.last_mut().unwrap() = 2;
        assert_eq!(MeshInfo::decode(&b), None);
        assert_eq!(
            mesh_summary(
                &MeshCounts {
                    contacts: 0,
                    own: 0,
                    relay: 0,
                    bytes: 0,
                    relaying: false
                },
                "0 B"
            ),
            "0 contactos verificados. Cola: 0 propios, 0 de otros (0 B). Reenvío para otros: desactivado."
        );
    }

    // ------------------------------------------------------ puentes de Tor

    use super::bridges::{self, PLAN_BUNDLE, PLAN_DIRECT, PLAN_EXPIRED, PLAN_LOST, PLAN_OWN};

    fn bridges_reply(plan: i32, count: i32, own: &str) -> CallResult {
        let mut v = plan.to_le_bytes().to_vec();
        v.extend_from_slice(&count.to_le_bytes());
        v.extend_from_slice(own.as_bytes());
        CallResult::Ok(v)
    }

    fn pair(a: i32, b: i32) -> CallResult {
        let mut v = a.to_le_bytes().to_vec();
        v.extend_from_slice(&b.to_le_bytes());
        CallResult::Ok(v)
    }

    /// Responde a la última orden enviada a `target`.
    fn answer(rt: &mut Runtime<Settings>, host: &Rc<RefCell<Host>>, target: &str, r: CallResult) {
        let id = calls(host, target).last().expect(target).0;
        rt.call_result(id, r);
    }

    fn type_text(rt: &mut Runtime<Settings>, text: &str) {
        let id = rt.tree().find_by_tag("bridges-field").expect("campo");
        rt.event(
            id.to_u64(),
            unbound_ui::EventKind::TextChanged(text.to_string()),
        );
    }

    /// Pantalla principal verificada con los puentes ya leídos.
    fn with_bridges(
        plan: i32,
        count: i32,
        own: &str,
    ) -> (Runtime<Settings>, u64, Rc<RefCell<Host>>) {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        answer(
            &mut rt,
            &host,
            action::BRIDGES,
            bridges_reply(plan, count, own),
        );
        (rt, sub, host)
    }

    #[test]
    fn section_says_how_tor_leaves() {
        for (plan, n, label) in [
            (PLAN_DIRECT, 0, bridges::ADD),
            (PLAN_OWN, 1, bridges::CHANGE),
            (PLAN_OWN, 3, bridges::CHANGE),
            (PLAN_BUNDLE, 2, bridges::CHANGE),
            (PLAN_EXPIRED, 0, bridges::CHANGE),
            (PLAN_LOST, 0, bridges::CHANGE),
        ] {
            let (rt, _, _) = with_bridges(plan, n, "");
            let text = shown(&rt, "bridges-summary").unwrap();
            assert!(
                !text.is_empty() && (n < 2 || text.contains(&n.to_string())),
                "{text}"
            );
            assert_eq!(shown(&rt, "bridges-open").as_deref(), Some(label));
        }
        // Sin respuesta no se afirma nada.
        let (mut rt, sub, _) = start_with(None);
        verified(&mut rt, sub, 1);
        assert_eq!(shown(&rt, "bridges-summary"), None);
        assert_eq!(shown(&rt, "bridges-open").as_deref(), Some(bridges::ADD));
    }

    #[test]
    fn saves_once_and_goes_back_to_settings() {
        let (mut rt, _, host) = with_bridges(PLAN_DIRECT, 0, "");
        tap(&mut rt, "bridges-open");
        assert_eq!(shown(&rt, "bridges-field").as_deref(), Some(""));
        assert_eq!(shown(&rt, "bridges-clear"), None, "no hay nada que quitar");
        type_text(&mut rt, "obfs4 x\nñ");
        tap(&mut rt, "bridges-save");
        tap(&mut rt, "bridges-save");
        let sent = calls(&host, action::SET_BRIDGES);
        assert_eq!(sent.len(), 1, "un toque de más no manda otra petición");
        assert_eq!(sent[0].1, "obfs4 x\nñ".as_bytes());
        let reads = calls(&host, action::BRIDGES).len();
        answer(
            &mut rt,
            &host,
            action::SET_BRIDGES,
            pair(bridges::REASON_OK, 0),
        );
        assert!(rt.app().bridge_edit.is_none());
        assert_eq!(calls(&host, action::BRIDGES).len(), reads + 1);
        assert_eq!(
            calls(&host, platform::TOAST).last().unwrap().1,
            platform::toast(bridges::SAVED, true)
        );
        answer(
            &mut rt,
            &host,
            action::BRIDGES,
            bridges_reply(PLAN_OWN, 1, "obfs4 x"),
        );
        assert_eq!(
            shown(&rt, "bridges-summary").as_deref(),
            Some("Tor sale por un puente tuyo.")
        );
    }

    #[test]
    fn rejected_lines_stay_with_the_reason() {
        let (mut rt, _, host) = with_bridges(PLAN_DIRECT, 0, "");
        tap(&mut rt, "bridges-open");
        type_text(&mut rt, "hola");
        tap(&mut rt, "bridges-save");
        answer(&mut rt, &host, action::SET_BRIDGES, pair(4, 2));
        assert_eq!(
            shown(&rt, "bridges-error").as_deref(),
            Some("Línea 2: No es la línea de un puente.")
        );
        assert_eq!(shown(&rt, "bridges-field").as_deref(), Some("hola"));
        // Sin servicio: aviso, y se puede volver a intentar.
        tap(&mut rt, "bridges-save");
        assert_eq!(shown(&rt, "bridges-error"), None);
        answer(&mut rt, &host, action::SET_BRIDGES, CallResult::Unavailable);
        assert_eq!(
            calls(&host, platform::TOAST).last().unwrap().1,
            platform::toast(TUNNEL_MISSING, true)
        );
        tap(&mut rt, "bridges-save");
        assert_eq!(calls(&host, action::SET_BRIDGES).len(), 3);
        // Un texto enorme no llega al servicio.
        answer(&mut rt, &host, action::SET_BRIDGES, pair(4, 1));
        type_text(&mut rt, &"x".repeat(bridges::MAX_BYTES + 1));
        tap(&mut rt, "bridges-save");
        assert_eq!(calls(&host, action::SET_BRIDGES).len(), 3);
        assert!(shown(&rt, "bridges-error").is_some());
    }

    #[test]
    fn going_back_to_direct_tor_needs_a_confirmation() {
        for plan in [PLAN_OWN, PLAN_EXPIRED, PLAN_LOST] {
            let (mut rt, _, host) = with_bridges(plan, 1, "a b");
            tap(&mut rt, "bridges-open");
            assert_eq!(shown(&rt, "bridges-field").as_deref(), Some("a b"));
            tap(&mut rt, "bridges-clear");
            tap(&mut rt, "dismiss");
            assert!(calls(&host, action::CLEAR_BRIDGES).is_empty());
            tap(&mut rt, "bridges-clear");
            tap(&mut rt, "confirm");
            assert_eq!(calls(&host, action::CLEAR_BRIDGES).len(), 1);
            answer(
                &mut rt,
                &host,
                action::CLEAR_BRIDGES,
                CallResult::Ok(RESULT_OK.to_le_bytes().to_vec()),
            );
            assert!(rt.app().bridge_edit.is_none());
        }
        // Los de un paquete vigente no se quitan desde aquí.
        let (mut rt, _, _) = with_bridges(PLAN_BUNDLE, 2, "");
        tap(&mut rt, "bridges-open");
        assert_eq!(shown(&rt, "bridges-clear"), None);
    }

    #[test]
    fn failed_removal_says_so() {
        let (mut rt, _, host) = with_bridges(PLAN_OWN, 1, "a b");
        tap(&mut rt, "bridges-open");
        tap(&mut rt, "bridges-clear");
        tap(&mut rt, "confirm");
        answer(
            &mut rt,
            &host,
            action::CLEAR_BRIDGES,
            CallResult::Ok(6i32.to_le_bytes().to_vec()),
        );
        assert!(shown(&rt, "bridges-error").unwrap().contains("Desbloquea"));
        tap(&mut rt, "bridges-save");
        assert_eq!(calls(&host, action::SET_BRIDGES).len(), 1, "sigue usable");
    }

    #[test]
    fn bridges_screen_survives_recreation_and_back_closes_it() {
        let (mut rt, _, host) = with_bridges(PLAN_OWN, 1, "guardado");
        assert_eq!(rt.app().back(), None);
        tap(&mut rt, "bridges-open");
        type_text(&mut rt, "borrador ñ");
        tap(&mut rt, "bridges-save");
        answer(&mut rt, &host, action::SET_BRIDGES, pair(8, 1));
        tap(&mut rt, "bridges-clear");
        let saved = rt.app().save().unwrap();
        let (mut rt, sub, host) = start_with(Some(&saved));
        assert_eq!(shown(&rt, "bridges-field").as_deref(), Some("borrador ñ"));
        assert!(
            shown(&rt, "bridges-error")
                .unwrap()
                .starts_with("Línea 1: ")
        );
        assert!(rt.tree().find_by_tag("confirm").is_some());
        // Lo que contesta el servicio no pisa el borrador.
        verified(&mut rt, sub, 1);
        answer(
            &mut rt,
            &host,
            action::BRIDGES,
            bridges_reply(PLAN_OWN, 1, "guardado"),
        );
        assert_eq!(shown(&rt, "bridges-field").as_deref(), Some("borrador ñ"));
        tap(&mut rt, "dismiss");
        assert_eq!(rt.app().back(), Some(Msg::CloseBridges));
        rt.back();
        assert_eq!(shown(&rt, "bridges-field"), None);
        assert!(shown(&rt, "bridges-open").is_some());
        assert_eq!(rt.app().save(), None);
    }

    #[test]
    fn damaged_saved_bridges_screen_is_dropped() {
        for bad in [vec![3], vec![3, 0, 0, 0, 0, 0, 1, 0, 0], {
            let mut v = vec![3, 0, 0, 0, 0, 0, 1];
            Edit::default().encode(&mut v);
            v.push(0xff);
            v
        }] {
            let (rt, _, _) = start_with(Some(&bad));
            assert!(rt.app().bridge_edit.is_none(), "{bad:?}");
        }
    }

    #[test]
    fn wizard_reaches_bridges_before_connecting() {
        let (mut rt, host) = start_setup(None);
        let setup = sub_id(&host, SETUP_SOURCE);
        rt.platform_event(setup, PlatformEvent::Data(vec![1, 0]));
        assert_eq!(
            shown(&rt, "bridges-open").as_deref(),
            Some(bridges::SETUP_ADD)
        );
        tap(&mut rt, "bridges-open");
        type_text(&mut rt, "x");
        tap(&mut rt, "bridges-save");
        answer(
            &mut rt,
            &host,
            action::SET_BRIDGES,
            pair(bridges::REASON_OK, 0),
        );
        answer(
            &mut rt,
            &host,
            action::BRIDGES,
            bridges_reply(PLAN_OWN, 2, "x"),
        );
        assert!(
            shown(&rt, "setup-continue").is_some(),
            "vuelve al asistente"
        );
        assert!(shown(&rt, "bridges-summary").unwrap().contains('2'));
    }

    #[test]
    fn a_block_because_of_bridges_refreshes_the_section() {
        let (mut rt, sub, host) = with_bridges(PLAN_OWN, 1, "a");
        let reads = || calls(&host, action::BRIDGES).len();
        let n = reads();
        let blocked = |cause: &str| Event::Status {
            epoch: 1,
            status: TunnelStatus {
                state: STATE_BLOCKED,
                cause: cause.into(),
                ..ready_tor()
            },
        };
        send(&mut rt, sub, blocked("bridges-expired"));
        assert_eq!(reads(), n + 1);
        send(&mut rt, sub, blocked("bridges-expired"));
        assert_eq!(reads(), n + 1, "sin cambio no se vuelve a leer");
        send(&mut rt, sub, blocked("cambio de modo"));
        assert_eq!(reads(), n + 2);
        assert!(status::describe_cause("bridges-expired").contains("vigente"));
    }

    #[test]
    fn every_reason_has_its_text() {
        let texts: Vec<String> = (1..=bridges::REASON_STORAGE)
            .map(|r| bridges::error_text(r, 0))
            .collect();
        for (i, t) in texts.iter().enumerate() {
            assert!(!texts[..i].contains(t), "repetido: {t}");
            assert_ne!(*t, bridges::error_text(99, 0));
        }
    }

    // ------------------------------------------------- salida por la malla

    use super::egress::{self, Share};

    fn toggle(rt: &mut Runtime<Settings>, tag: &str, on: bool) {
        let id = rt.tree().find_by_tag(tag).expect(tag);
        rt.event(id.to_u64(), unbound_ui::EventKind::Toggle(on));
    }

    fn switch_state(rt: &Runtime<Settings>, tag: &str) -> (bool, bool) {
        let p = rt
            .tree()
            .props(rt.tree().find_by_tag(tag).unwrap())
            .unwrap();
        (p.checked, p.enabled)
    }

    fn mesh_with_share(share: Option<&Share>) -> Vec<u8> {
        let mut b = mesh_bytes(true, Some((2, 0, 0, 0, false)));
        match share {
            Some(s) => b.extend_from_slice(&s.encode()),
            None => b.push(0),
        }
        b
    }

    fn share(active: bool, used: i64) -> Share {
        Share {
            active,
            quota: egress::QUOTA,
            used,
            expires_at: 1_800_000_000_000,
        }
    }

    #[test]
    fn using_a_contact_is_read_per_binding_and_set_once() {
        let (mut rt, sub, host) = start_with(None);
        // Sin respuesta del túnel, el interruptor no hace nada.
        assert_eq!(switch_state(&rt, "egress-use"), (false, false));
        verified(&mut rt, sub, 1);
        let reads = calls(&host, egress::action::USE);
        assert_eq!(reads.len(), 1);
        rt.call_result(reads[0].0, CallResult::Ok(vec![0]));
        assert_eq!(switch_state(&rt, "egress-use"), (false, true));

        toggle(&mut rt, "egress-use", true);
        // Sin contestar, un segundo toque no manda otra petición (ni aunque
        // llegue a la app con el interruptor inactivo).
        toggle(&mut rt, "egress-use", true);
        rt.send(Msg::ToggleMeshEgress(true));
        let sets = calls(&host, egress::action::SET_USE);
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].1, vec![1]);
        assert!(!switch_state(&rt, "egress-use").1);
        rt.call_result(sets[0].0, CallResult::Ok(vec![1]));
        assert_eq!(switch_state(&rt, "egress-use"), (true, true));

        // El valor vigente no pide nada.
        toggle(&mut rt, "egress-use", true);
        assert_eq!(calls(&host, egress::action::SET_USE).len(), 1);

        // Túnel caído al apagarlo: se avisa y no cambia.
        toggle(&mut rt, "egress-use", false);
        let sets = calls(&host, egress::action::SET_USE);
        rt.call_result(sets[1].0, CallResult::Unavailable);
        assert_eq!(switch_state(&rt, "egress-use"), (true, true));
        assert!(calls(&host, platform::TOAST).iter().any(|(_, a)| {
            a.windows(TUNNEL_MISSING.len())
                .any(|w| w == TUNNEL_MISSING.as_bytes())
        }));

        // Lo leído en una vinculación perdida no se muestra.
        send(&mut rt, sub, Event::Lost { epoch: 1 });
        assert_eq!(switch_state(&rt, "egress-use"), (false, false));
        verified(&mut rt, sub, 2);
        assert_eq!(switch_state(&rt, "egress-use"), (false, false));
        let reads = calls(&host, egress::action::USE);
        assert_eq!(reads.len(), 2);
        // Un túnel sin salida por la malla: el interruptor sigue inactivo.
        rt.call_result(reads[1].0, CallResult::Unavailable);
        assert_eq!(switch_state(&rt, "egress-use"), (false, false));
        toggle(&mut rt, "egress-use", true);
        assert_eq!(calls(&host, egress::action::SET_USE).len(), 2);
    }

    #[test]
    fn a_late_read_from_a_lost_binding_is_ignored() {
        let (mut rt, sub, host) = start_with(None);
        verified(&mut rt, sub, 1);
        send(&mut rt, sub, Event::Lost { epoch: 1 });
        verified(&mut rt, sub, 2);
        let reads = calls(&host, egress::action::USE);
        assert_eq!(reads.len(), 2);
        rt.call_result(reads[1].0, CallResult::Ok(vec![1]));
        assert_eq!(switch_state(&rt, "egress-use"), (true, true));
        // La respuesta de la vinculación perdida llega tarde: no pisa la vigente.
        rt.call_result(reads[0].0, CallResult::Ok(vec![0]));
        assert_eq!(switch_state(&rt, "egress-use"), (true, true));
    }

    #[test]
    fn sharing_asks_first_and_stopping_does_not() {
        let (mut rt, _sub, host) = start_with(None);
        let mesh = sub_id(&host, MESH_SOURCE);
        // Servicio sin salida por la malla: inactivo.
        rt.platform_event(mesh, PlatformEvent::Data(mesh_with_share(None)));
        assert_eq!(switch_state(&rt, "egress-share"), (false, false));
        toggle(&mut rt, "egress-share", true);
        assert_eq!(shown(&rt, "dialog-title"), None);

        rt.platform_event(
            mesh,
            PlatformEvent::Data(mesh_with_share(Some(&share(false, 0)))),
        );
        assert_eq!(switch_state(&rt, "egress-share"), (false, true));
        assert_eq!(
            shown(&rt, "egress-share-help").as_deref(),
            Some(egress::SHARE_HELP)
        );

        // Cancelar no pide nada.
        toggle(&mut rt, "egress-share", true);
        assert_eq!(
            shown(&rt, "dialog-title").as_deref(),
            Some(egress::SHARE_TITLE)
        );
        assert_eq!(
            shown(&rt, "dialog-text").as_deref(),
            Some(egress::SHARE_MSG)
        );
        tap(&mut rt, "dismiss");
        assert_eq!(shown(&rt, "dialog-title"), None);
        assert!(calls(&host, egress::action::SHARE).is_empty());

        // Una confirmación, una petición, con la cuota y el plazo.
        toggle(&mut rt, "egress-share", true);
        let confirm = rt.tree().find_by_tag("confirm").unwrap().to_u64();
        rt.event(confirm, unbound_ui::EventKind::Click);
        rt.event(confirm, unbound_ui::EventKind::Click);
        rt.send(Msg::ConfirmShare);
        let sent = calls(&host, egress::action::SHARE);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1, egress::share_args(true));
        assert_eq!(sent[0].1.len(), 17);
        assert_eq!(sent[0].1[0], 1);
        assert_eq!(
            i64::from_le_bytes(sent[0].1[1..9].try_into().unwrap()),
            200_000_000
        );
        assert_eq!(
            i64::from_le_bytes(sent[0].1[9..].try_into().unwrap()),
            86_400_000
        );
        assert!(!switch_state(&rt, "egress-share").1);
        rt.call_result(sent[0].0, CallResult::Ok(Vec::new()));
        assert_eq!(switch_state(&rt, "egress-share"), (true, true));
        assert_eq!(
            shown(&rt, "egress-share-help").as_deref(),
            Some(
                format!(
                    "{} Compartiendo: 0 MB de 200 MB usados.",
                    egress::SHARE_HELP
                )
                .as_str()
            )
        );

        // Lo que dice el servicio en la siguiente lectura.
        rt.platform_event(
            mesh,
            PlatformEvent::Data(mesh_with_share(Some(&share(true, 13_545_282)))),
        );
        assert_eq!(
            shown(&rt, "egress-share-help").as_deref(),
            Some(
                format!(
                    "{} Compartiendo: 13 MB de 200 MB usados.",
                    egress::SHARE_HELP
                )
                .as_str()
            )
        );

        // Apagar no pregunta, y sin contestar no se manda otra vez.
        toggle(&mut rt, "egress-share", false);
        rt.send(Msg::ToggleShare(false));
        assert_eq!(shown(&rt, "dialog-title"), None);
        let sent = calls(&host, egress::action::SHARE);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].1, egress::share_args(false));
        assert_eq!(sent[1].1, vec![0; 17]);
        // Servicio caído: se avisa y sigue como estaba.
        rt.call_result(sent[1].0, CallResult::Unavailable);
        assert_eq!(switch_state(&rt, "egress-share"), (true, true));
        assert_eq!(rt.app().egress_requests, 2);

        // Sin servicio, nada que compartir.
        rt.platform_event(mesh, PlatformEvent::Lost);
        assert_eq!(switch_state(&rt, "egress-share"), (false, false));
    }

    #[test]
    fn a_lost_mesh_service_closes_the_share_dialog() {
        let (mut rt, _sub, host) = start_with(None);
        let mesh = sub_id(&host, MESH_SOURCE);
        rt.platform_event(
            mesh,
            PlatformEvent::Data(mesh_with_share(Some(&share(false, 0)))),
        );
        toggle(&mut rt, "egress-share", true);
        assert!(shown(&rt, "dialog-title").is_some());
        rt.platform_event(mesh, PlatformEvent::Lost);
        assert_eq!(shown(&rt, "dialog-title"), None);
        rt.send(Msg::ConfirmShare);
        assert!(calls(&host, egress::action::SHARE).is_empty());
    }

    #[test]
    fn share_tail_decodes_and_rejects_garbage() {
        // Sin cola (servicio anterior) y con «sin salida».
        let old = MeshInfo::decode(&mesh_bytes(true, Some((1, 2, 3, 4, true)))).unwrap();
        assert_eq!(old.share, None);
        assert!(old.counts.is_some());
        let none = MeshInfo::decode(&mesh_with_share(None)).unwrap();
        assert_eq!(none.share, None);
        let s = share(true, 5);
        let got = MeshInfo::decode(&mesh_with_share(Some(&s))).unwrap();
        assert_eq!(got.share, Some(s.clone()));

        let mut bad = mesh_with_share(Some(&s));
        bad.pop();
        assert_eq!(MeshInfo::decode(&bad), None);
        let mut bad = mesh_with_share(Some(&s));
        let at = bad.len() - 25;
        bad[at] = 2;
        assert_eq!(MeshInfo::decode(&bad), None);
        let mut bad = mesh_with_share(None);
        bad.push(0);
        assert_eq!(MeshInfo::decode(&bad), None);
        assert_eq!(Share::decode(&[2]), None);
        // Los mismos bytes que fija SettingsHostTest.egressLayout (Java).
        let java = [
            1u8, 1, 0, 0xc2, 0xeb, 0x0b, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(
            Share::decode(&java),
            Some(Some(Share {
                active: true,
                quota: 200_000_000,
                used: 5,
                expires_at: 1,
            }))
        );

        assert_eq!(egress::megabytes(0), "0 MB");
        assert_eq!(egress::megabytes(1), "menos de 1 MB");
        assert_eq!(egress::megabytes(999_999), "menos de 1 MB");
        assert_eq!(egress::megabytes(1_000_000), "1 MB");
        assert_eq!(egress::megabytes(-5), "0 MB");
        assert_eq!(share(false, 1).line(), None);
    }
}
