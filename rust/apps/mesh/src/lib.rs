//! APP-7: mensajes locales por la malla, las pantallas de `apps/mesh`
//! (`MeshActivity` y `ConversationActivity`) en Rust. Desde el 2026-12-15 son
//! las únicas: las Java se retiraron y sus textos quedan fijados en
//! `tests/golden/java-strings.xml` (`tests/java_texts.rs`). Los nombres de
//! métodos Java que se citan abajo son de esa versión (historial de git).
//!
//! Prueba decisiva: con el mismo servicio y los mismos datos, la pantalla
//! hace exactamente las mismas llamadas que la app Java y muestra los mismos
//! textos, y el estado (pantalla, borrador, caducidad y diálogo abierto)
//! sobrevive a rotar y a la muerte del proceso. Reglas:
//!
//! - Todo lo que se muestra viene del servicio (`IUnboundMesh` versión 2) por
//!   dos fuentes del puente: la instantánea de la pantalla principal y el
//!   historial de la conversación abierta. Cada orden (añadir, revocar,
//!   reenviar, enviar…) es una sola llamada al servicio.
//! - Las horas y los tamaños los hace Android ([`platform::FORMAT`]), igual
//!   que `DateFormat.getTimeFormat` y `Formatter.formatShortFileSize` en la
//!   app Java. Una línea solo cambia cuando están todos sus textos: nunca se
//!   ve a medias.
//! - El código QR de la tarjeta es el de ZXing (`unbound_qr`, mismo módulo a
//!   módulo), con corrección M y margen de 2, como `Qr.encode`.
//! - Una sola actividad con dos pantallas, como haría Compose: «atrás» en la
//!   conversación vuelve a la principal.
//! - El texto escrito y el de los mensajes nunca se registran.

pub mod data;

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use unbound_ui::platform::{self, Format, PermissionResult};
use unbound_ui::{
    AlertDialog, App, Arrangement, CallResult, CancelToken, Capitalization, ColorRole, Ctx,
    DialogButton, ImeAction, KeyboardOptions, Modifier, PlatformEvent, Subscription, TextStyle, Ui,
    Vertical, dp,
};

use data::{Contact, Entry, Snapshot};

/// Fuente con la instantánea de la pantalla principal (`MeshBridge.java`).
pub const STATE_SOURCE: &str = "unbound.mesh.state";
/// Fuente con el historial de un contacto; argumentos: su id en UTF-8.
pub const CONVERSATION_SOURCE: &str = "unbound.mesh.conversation";

/// Órdenes del servicio de malla que atiende el puente (`MeshBridge.java`).
/// Cada una es una llamada a `IUnboundMesh`.
pub mod action {
    /// `MeshService.start`: el servicio, en primer plano si ya puede.
    pub const START: &str = "unbound.mesh.start";
    /// `permissionsChanged()`, tras pedir permisos.
    pub const PERMISSIONS_CHANGED: &str = "unbound.mesh.permissionsChanged";
    /// `setDiscoveryEnabled(true, hasta)`: `hasta:i64`.
    pub const DISCOVER: &str = "unbound.mesh.discover";
    /// `allowRelay(sí, cuota, vence)`: `sí:u8 cuota:i64 vence:i64`.
    pub const RELAY: &str = "unbound.mesh.relay";
    /// `addContact(url)` o `addContactAsNew(url)`: `nuevo:u8 url:utf8`;
    /// responde `código:i32` (`ADD_*`).
    pub const ADD_CONTACT: &str = "unbound.mesh.addContact";
    /// `confirmIdentityChange(id)`: `id:utf8`.
    pub const CONFIRM_IDENTITY: &str = "unbound.mesh.confirmIdentity";
    /// `revokePeer(id)`: `id:utf8`.
    pub const REVOKE: &str = "unbound.mesh.revoke";
    /// `purgeQueue()`.
    pub const PURGE: &str = "unbound.mesh.purge";
    /// `sendLocal(contacto, cuerpo, caducidad)`: `n:u16 contacto
    /// caducidad:i64 cuerpo`; responde `0 id` o `1 motivo` (`MeshException`).
    pub const SEND: &str = "unbound.mesh.send";
    /// Decodifica una imagen (PNG, JPEG…) a píxeles con el códec del
    /// sistema, reducida como `Qr.decodeImage` de la app Java: los
    /// argumentos son la imagen; responde `1 ancho:u32 alto:u32` y los
    /// píxeles ARGB de `Bitmap.getPixels` (u32 little-endian), o nada si es
    /// ilegible. El QR se lee después en Rust ([`unbound_qr`]).
    pub const IMAGE_PIXELS: &str = "unbound.mesh.imagePixels";
}

/// Respuesta de [`action::IMAGE_PIXELS`]: ancho, alto y los píxeles, solo si
/// el tamaño cuadra.
fn pixels(b: &[u8]) -> Option<(usize, usize, &[u8])> {
    if b.len() < 9 || b[0] != 1 {
        return None;
    }
    let w = u32::from_le_bytes(b[1..5].try_into().ok()?) as usize;
    let h = u32::from_le_bytes(b[5..9].try_into().ok()?) as usize;
    let len = w.checked_mul(h)?.checked_mul(4)?;
    (w > 0 && h > 0 && b.len() - 9 == len).then(|| (w, h, &b[9..]))
}

/// Imagen más grande que se lee para buscar un QR.
pub const MAX_IMAGE: u32 = 32 * 1024 * 1024;
/// Corrección de errores y margen de `Qr.encode`.
pub const QR_MARGIN: usize = 2;

/// Permisos que pide `MeshActivity.requestNeeded` en cada versión.
pub fn needed_permissions(sdk: u32) -> Vec<&'static str> {
    let mut v = if sdk == 0 || sdk >= 31 {
        vec![
            "android.permission.BLUETOOTH_SCAN",
            "android.permission.BLUETOOTH_CONNECT",
            "android.permission.BLUETOOTH_ADVERTISE",
        ]
    } else {
        vec!["android.permission.ACCESS_FINE_LOCATION"]
    };
    if sdk == 0 || sdk >= 33 {
        v.push("android.permission.POST_NOTIFICATIONS");
    }
    v
}

/// Qué pantalla se ve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    /// Conversación con un contacto (id y apodo, como los extras de
    /// `ConversationActivity`).
    Chat {
        id: String,
        nick: String,
    },
}

/// Diálogo abierto. Se guarda, así que vuelve tras rotar (como
/// `rememberSaveable`; los `AlertDialog` de la app Java se pierden).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// Tarjeta propia como QR.
    Qr,
    /// Pegar una tarjeta: el texto del campo.
    Paste(String),
    /// La tarjeta es de un contacto conocido con otras claves: URL leída.
    KeyChanged(String),
    /// Aceptar las claves nuevas de un contacto.
    Identity {
        id: String,
        nick: String,
        fingerprint: String,
    },
    Revoke {
        id: String,
        nick: String,
    },
    Purge,
    /// Elegir la caducidad (el `Spinner` de la app Java): elegir cierra.
    Ttl,
}

/// Qué se sabe del servicio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Aún no llegó la primera instantánea.
    Waiting,
    Ready(Snapshot),
    /// Se perdió el servicio; se sigue viendo lo último que llegó, como la
    /// app Java, que solo cambia el aviso.
    Lost(Option<Snapshot>),
}

impl Link {
    pub fn snapshot(&self) -> Option<&Snapshot> {
        match self {
            Link::Ready(s) | Link::Lost(Some(s)) => Some(s),
            _ => None,
        }
    }
}

/// Textos de la pantalla principal que dependen de Android.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub relay: String,
    pub queue: String,
    pub discovery: String,
}

/// Una fila de la conversación ya formateada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    State(PlatformEvent),
    History(PlatformEvent),
    Formatted(PlatformEvent),
    PermissionsAsked(CallResult),
    PermissionResult(PlatformEvent),
    ShowQr,
    CopyCard,
    PickImage,
    PickerOpened(CallResult),
    Document(PlatformEvent),
    Pixels(CallResult),
    /// Texto del QR de la imagen, si había uno.
    Decoded(Option<String>),
    PasteCard,
    Clipboard(CallResult),
    PasteText(String),
    PasteConfirm,
    /// Respuesta de `addContact` para `url`.
    Added {
        url: String,
        result: CallResult,
    },
    AddAsNew,
    Open(String),
    AskRevoke(String),
    ConfirmIdentity,
    Revoke,
    AskPurge,
    Purge,
    Relay(bool),
    Discover,
    Dismiss,
    Draft(String),
    AskTtl,
    Ttl(usize),
    Send,
    Sent(CallResult),
    CloseChat,
    Done,
}

#[derive(Debug)]
pub struct Mesh {
    pub link: Link,
    pub screen: Screen,
    pub dialog: Option<Dialog>,
    pub draft: String,
    pub ttl: usize,
    /// Historial de la conversación abierta, tal como llegó.
    pub history: Option<Vec<Entry>>,
    /// Textos de Android de la última emisión.
    formatted: HashMap<Format, String>,
    /// Lo que pide la suscripción vigente, en orden.
    requests: Vec<Format>,
    pub lines: Lines,
    pub rows: Vec<Row>,
    /// Tarjeta y su QR ya calculado (solo con el diálogo abierto).
    qr: Option<(String, Option<String>)>,
    /// Instante con que se calcularon las líneas (milisegundos).
    now: i64,
    picking: bool,
    /// Borrador enviado y sin respuesta: otro toque no reenvía.
    sending: Option<String>,
    /// Llamadas hechas (diagnóstico y pruebas).
    pub sends: u32,
    pub adds: u32,
    pub permission_requests: u32,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn i32_of(b: &[u8]) -> Option<i32> {
    Some(i32::from_le_bytes(b.try_into().ok()?))
}

fn put_str(v: &mut Vec<u8>, s: &str) {
    v.extend_from_slice(&(s.len() as u32).to_le_bytes());
    v.extend_from_slice(s.as_bytes());
}

fn get_str(b: &[u8], i: &mut usize) -> Option<String> {
    let n = u32::from_le_bytes(b.get(*i..*i + 4)?.try_into().ok()?) as usize;
    let s = std::str::from_utf8(b.get(*i + 4..*i + 4 + n)?).ok()?;
    *i += 4 + n;
    Some(s.to_string())
}

/// Estado guardado: `1 pantalla:u8 [id apodo] caducidad:u8 borrador
/// diálogo:u8 [campos]`, cadenas `n:u32 utf8`.
fn encode_saved(m: &Mesh) -> Vec<u8> {
    let mut v = vec![1];
    match &m.screen {
        Screen::Home => v.push(0),
        Screen::Chat { id, nick } => {
            v.push(1);
            put_str(&mut v, id);
            put_str(&mut v, nick);
        }
    }
    v.push(m.ttl as u8);
    put_str(&mut v, &m.draft);
    match &m.dialog {
        None => v.push(0),
        Some(Dialog::Qr) => v.push(1),
        Some(Dialog::Paste(t)) => {
            v.push(2);
            put_str(&mut v, t);
        }
        Some(Dialog::KeyChanged(url)) => {
            v.push(3);
            put_str(&mut v, url);
        }
        Some(Dialog::Identity {
            id,
            nick,
            fingerprint,
        }) => {
            v.push(4);
            put_str(&mut v, id);
            put_str(&mut v, nick);
            put_str(&mut v, fingerprint);
        }
        Some(Dialog::Revoke { id, nick }) => {
            v.push(5);
            put_str(&mut v, id);
            put_str(&mut v, nick);
        }
        Some(Dialog::Purge) => v.push(6),
        Some(Dialog::Ttl) => v.push(7),
    }
    v
}

type Saved = (Screen, usize, String, Option<Dialog>);

fn decode_saved(b: &[u8]) -> Option<Saved> {
    let mut i = 1;
    if b.first() != Some(&1) {
        return None;
    }
    let screen = match *b.get(i)? {
        0 => {
            i += 1;
            Screen::Home
        }
        1 => {
            i += 1;
            let id = get_str(b, &mut i)?;
            let nick = get_str(b, &mut i)?;
            Screen::Chat { id, nick }
        }
        _ => return None,
    };
    let ttl = *b.get(i)? as usize;
    i += 1;
    if ttl >= data::TTL_MILLIS.len() {
        return None;
    }
    let draft = get_str(b, &mut i)?;
    let kind = *b.get(i)?;
    i += 1;
    let dialog = match kind {
        0 => None,
        1 => Some(Dialog::Qr),
        2 => Some(Dialog::Paste(get_str(b, &mut i)?)),
        3 => Some(Dialog::KeyChanged(get_str(b, &mut i)?)),
        4 => Some(Dialog::Identity {
            id: get_str(b, &mut i)?,
            nick: get_str(b, &mut i)?,
            fingerprint: get_str(b, &mut i)?,
        }),
        5 => Some(Dialog::Revoke {
            id: get_str(b, &mut i)?,
            nick: get_str(b, &mut i)?,
        }),
        6 => Some(Dialog::Purge),
        7 => Some(Dialog::Ttl),
        _ => return None,
    };
    (i == b.len()).then_some((screen, ttl, draft, dialog))
}

/// Clave estable de un mensaje para la lista (su id es aleatorio, 32 hex).
fn row_key(id: &str) -> u64 {
    if let Some(Ok(k)) = id.get(..16).map(|h| u64::from_str_radix(h, 16)) {
        return k;
    }
    // FNV-1a para ids que no sean hexadecimales.
    id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl Mesh {
    fn snapshot(&self) -> Option<&Snapshot> {
        self.link.snapshot()
    }

    /// Textos de Android que necesita la pantalla visible, en orden.
    pub fn needed_formats(&self) -> Vec<Format> {
        let mut v = Vec::new();
        match &self.screen {
            Screen::Home => {
                v.push(Format::ShortFileSize(data::RELAY_QUOTA));
                if let Some(s) = self.snapshot() {
                    v.push(Format::ShortFileSize(s.queue.total_bytes));
                    if s.status.discovery_active && s.status.discovery_until > self.now {
                        v.push(Format::Time(s.status.discovery_until));
                    }
                }
            }
            Screen::Chat { .. } => {
                for e in self.history.iter().flatten() {
                    let f = Format::Time(e.at);
                    if !v.contains(&f) {
                        v.push(f);
                    }
                }
            }
        }
        v
    }

    fn fmt(&self, f: Format) -> Option<&str> {
        self.formatted.get(&f).map(String::as_str)
    }

    /// Rehace los textos que ya tienen todo lo que necesitan; los demás se
    /// quedan como estaban hasta que llegue lo que falta.
    fn refresh_lines(&mut self) {
        self.now = now_ms();
        // El QR se calcula una vez por tarjeta, no en cada composición.
        match (&self.dialog, self.link.snapshot()) {
            (Some(Dialog::Qr), Some(s)) => {
                if self
                    .qr
                    .as_ref()
                    .is_none_or(|(url, _)| *url != s.identity_url)
                {
                    self.qr = Some((s.identity_url.clone(), qr_image(&s.identity_url)));
                }
            }
            (Some(Dialog::Qr), None) => {}
            _ => self.qr = None,
        }
        if let Some(q) = self.fmt(Format::ShortFileSize(data::RELAY_QUOTA)) {
            self.lines.relay = data::relay_text(q);
        }
        if let Some(s) = self.snapshot().cloned() {
            if let Some(size) = self.fmt(Format::ShortFileSize(s.queue.total_bytes)) {
                self.lines.queue = data::queue_line(s.queue.own_items, s.queue.relay_items, size);
            }
            if s.status.discovery_active && s.status.discovery_until > self.now {
                if let Some(t) = self.fmt(Format::Time(s.status.discovery_until)) {
                    self.lines.discovery = data::discovery_active(t);
                }
            } else {
                self.lines.discovery = data::DISCOVERY.to_string();
            }
        }
        if let (Screen::Chat { nick, .. }, Some(history)) = (&self.screen, &self.history) {
            let mut rows = Vec::with_capacity(history.len());
            for e in history {
                let Some(time) = self.formatted.get(&Format::Time(e.at)) else {
                    return;
                };
                let text = if e.outgoing {
                    format!(
                        "{time} · Tú: {}\n    {}",
                        e.text,
                        data::state_label(e.state)
                    )
                } else {
                    format!("{time} · {nick}: {}", e.text)
                };
                rows.push(Row {
                    key: row_key(&e.id),
                    text,
                });
            }
            self.rows = rows;
        }
    }

    fn open_chat(&mut self, id: String, nick: String) {
        self.screen = Screen::Chat { id, nick };
        self.history = None;
        self.rows.clear();
        self.ttl = data::DEFAULT_TTL;
        self.draft.clear();
        self.sending = None;
    }

    fn close_chat(&mut self) {
        self.screen = Screen::Home;
        self.history = None;
        self.rows.clear();
        self.draft.clear();
        self.sending = None;
    }

    fn add(&mut self, ctx: &mut Ctx<Msg>, url: String, as_new: bool) {
        // Sin servicio, la app Java no hace nada.
        if !matches!(self.link, Link::Ready(_)) {
            return;
        }
        self.adds += 1;
        let mut args = vec![u8::from(as_new)];
        args.extend_from_slice(url.as_bytes());
        ctx.call(action::ADD_CONTACT, args, move |result| {
            Some(Msg::Added { url, result })
        });
    }
}

fn toast(ctx: &mut Ctx<Msg>, text: &str) {
    // La app Java usa siempre LENGTH_LONG.
    ctx.call(platform::TOAST, platform::toast(text, true), |_| {
        Some(Msg::Done)
    });
}

fn call(ctx: &mut Ctx<Msg>, target: &'static str, args: Vec<u8>) {
    ctx.call(target, args, |_| Some(Msg::Done));
}

impl App for Mesh {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, ctx: &mut Ctx<Msg>) -> Self {
        let (screen, ttl, draft, dialog) = saved.and_then(decode_saved).unwrap_or((
            Screen::Home,
            data::DEFAULT_TTL,
            String::new(),
            None,
        ));
        let mut m = Mesh {
            link: Link::Waiting,
            screen,
            dialog,
            draft,
            ttl,
            history: None,
            formatted: HashMap::new(),
            requests: Vec::new(),
            lines: Lines {
                discovery: data::DISCOVERY.to_string(),
                ..Lines::default()
            },
            rows: Vec::new(),
            qr: None,
            now: now_ms(),
            picking: false,
            sending: None,
            sends: 0,
            adds: 0,
            permission_requests: 0,
        };
        // Como MeshActivity.onCreate: pedir lo que falte y arrancar el
        // servicio, en ese orden, cada vez que se crea la pantalla.
        let perms = needed_permissions(ctx.env().sdk_int);
        m.permission_requests += 1;
        ctx.call(
            platform::REQUEST_PERMISSIONS,
            platform::request_permissions(&perms),
            |r| Some(Msg::PermissionsAsked(r)),
        );
        call(ctx, action::START, Vec::new());
        m.requests = m.needed_formats();
        m
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::State(PlatformEvent::Data(b)) => match data::decode_snapshot(&b) {
                Some(s) => self.link = Link::Ready(s),
                None => self.link = Link::Lost(self.snapshot().cloned()),
            },
            Msg::State(PlatformEvent::Lost) => self.link = Link::Lost(self.snapshot().cloned()),
            Msg::History(PlatformEvent::Data(b)) => {
                if let Some(h) = data::decode_history(&b) {
                    self.history = Some(h);
                }
            }
            Msg::History(PlatformEvent::Lost) => {}
            Msg::Formatted(PlatformEvent::Data(b)) => {
                if let Some(texts) = platform::decode_formats(&b)
                    && texts.len() == self.requests.len()
                {
                    self.formatted = self.requests.iter().copied().zip(texts).collect();
                }
            }
            Msg::Formatted(PlatformEvent::Lost) => {}
            Msg::PermissionsAsked(r) => {
                // Ya concedidos: la app Java no pide nada ni reinicia nada.
                let _ = r;
            }
            Msg::PermissionResult(PlatformEvent::Data(b)) => {
                // onRequestPermissionsResult: concedidos o no, el servicio
                // reinicia los transportes y pasa a primer plano si puede.
                if PermissionResult::decode(&b).is_some() {
                    call(ctx, action::PERMISSIONS_CHANGED, Vec::new());
                }
            }
            Msg::PermissionResult(PlatformEvent::Lost) => {}
            Msg::ShowQr => {
                if matches!(self.link, Link::Ready(_)) {
                    self.dialog = Some(Dialog::Qr);
                }
            }
            Msg::CopyCard => {
                if let Link::Ready(s) = &self.link {
                    ctx.call(
                        platform::CLIPBOARD_COPY,
                        platform::clipboard_copy(data::MY_CARD, &s.identity_url),
                        |_| Some(Msg::Done),
                    );
                }
            }
            Msg::PickImage => {
                if !self.picking {
                    self.picking = true;
                    ctx.call(
                        platform::OPEN_DOCUMENT,
                        platform::open_document_of(MAX_IMAGE, "image/*"),
                        |r| Some(Msg::PickerOpened(r)),
                    );
                }
            }
            Msg::PickerOpened(r) => {
                if !matches!(r, CallResult::Ok(_)) {
                    self.picking = false;
                }
            }
            Msg::Document(PlatformEvent::Data(b)) => {
                self.picking = false;
                match platform::Document::decode(&b) {
                    Some(platform::Document::Cancelled) => {}
                    Some(platform::Document::Read(image)) => {
                        ctx.call(action::IMAGE_PIXELS, image, |r| Some(Msg::Pixels(r)));
                    }
                    // Demasiado grande o ilegible: la app Java no encuentra QR.
                    _ => toast(ctx, data::NO_QR),
                }
            }
            Msg::Document(PlatformEvent::Lost) => self.picking = false,
            Msg::Pixels(r) => match r {
                CallResult::Ok(b) if pixels(&b).is_some() => {
                    // Lectura fuera del hilo de interfaz, como el hilo
                    // `unbound-qr` del puente Java.
                    ctx.spawn("qr", move |_t: &CancelToken| {
                        let (w, h, argb) = pixels(&b)?;
                        Some(Msg::Decoded(unbound_qr::decode_argb_le(w, h, argb).ok()))
                    });
                }
                // Ilegible: la app Java tampoco encuentra QR.
                _ => toast(ctx, data::NO_QR),
            },
            Msg::Decoded(Some(url)) => self.add(ctx, url, false),
            Msg::Decoded(None) => toast(ctx, data::NO_QR),
            Msg::PasteCard => {
                if self.dialog.is_none() {
                    ctx.call(platform::CLIPBOARD_READ, Vec::new(), |r| {
                        Some(Msg::Clipboard(r))
                    });
                }
            }
            Msg::Clipboard(r) => {
                if self.dialog.is_none() {
                    let text = match r {
                        CallResult::Ok(b) => platform::clipboard_text(&b)
                            .filter(|t| t.starts_with(data::CARD_PREFIX))
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    self.dialog = Some(Dialog::Paste(text));
                }
            }
            Msg::PasteText(t) => {
                if let Some(Dialog::Paste(text)) = &mut self.dialog {
                    *text = t;
                }
            }
            Msg::PasteConfirm => {
                if let Some(Dialog::Paste(text)) = self.dialog.take() {
                    self.add(ctx, text.trim().to_string(), false);
                }
            }
            Msg::Added { url, result } => {
                let code = match result {
                    CallResult::Ok(b) => i32_of(&b),
                    _ => None,
                };
                match code {
                    Some(data::ADD_OK) => toast(ctx, data::ADDED),
                    Some(data::ADD_ALREADY_KNOWN) => toast(ctx, data::ADD_KNOWN),
                    // Misma persona con claves nuevas u otra con el mismo
                    // nombre: se pregunta antes de tocar el contacto.
                    Some(data::ADD_KEY_CHANGED_CODE) => self.dialog = Some(Dialog::KeyChanged(url)),
                    Some(data::ADD_SELF_CODE) => toast(ctx, data::ADD_SELF),
                    // ADD_INVALID, un código desconocido o el servicio caído
                    // (la app Java no llega a llamar sin servicio).
                    Some(_) => toast(ctx, data::ADD_INVALID),
                    None => toast(ctx, data::SERVICE_UNAVAILABLE),
                }
            }
            Msg::AddAsNew => {
                if let Some(Dialog::KeyChanged(url)) = self.dialog.take() {
                    self.add(ctx, url, true);
                }
            }
            Msg::Open(id) => {
                let contact = self
                    .snapshot()
                    .and_then(|s| s.contacts.iter().find(|c| c.id == id))
                    .cloned();
                if let Some(c) = contact {
                    if c.changed {
                        self.dialog = Some(Dialog::Identity {
                            id: c.id,
                            nick: c.nickname,
                            fingerprint: c.pending_fingerprint,
                        });
                    } else {
                        self.open_chat(c.id, c.nickname);
                    }
                }
            }
            Msg::AskRevoke(id) => {
                if let Some(c) = self
                    .snapshot()
                    .and_then(|s| s.contacts.iter().find(|c| c.id == id))
                {
                    self.dialog = Some(Dialog::Revoke {
                        id: c.id.clone(),
                        nick: c.nickname.clone(),
                    });
                }
            }
            Msg::ConfirmIdentity => {
                if let Some(Dialog::Identity { id, .. }) = self.dialog.take() {
                    call(ctx, action::CONFIRM_IDENTITY, id.into_bytes());
                }
            }
            Msg::Revoke => {
                if let Some(Dialog::Revoke { id, .. }) = self.dialog.take() {
                    call(ctx, action::REVOKE, id.into_bytes());
                }
            }
            Msg::AskPurge => self.dialog = Some(Dialog::Purge),
            Msg::Purge => {
                if self.dialog.take() == Some(Dialog::Purge) {
                    call(ctx, action::PURGE, Vec::new());
                }
            }
            Msg::Relay(on) => {
                if matches!(self.link, Link::Ready(_)) {
                    let mut args = vec![u8::from(on)];
                    args.extend_from_slice(&data::RELAY_QUOTA.to_le_bytes());
                    args.extend_from_slice(&(now_ms() + data::RELAY_DURATION).to_le_bytes());
                    call(ctx, action::RELAY, args);
                }
            }
            Msg::Discover => {
                if matches!(self.link, Link::Ready(_)) {
                    let until = now_ms() + data::DISCOVERY_DURATION;
                    call(ctx, action::DISCOVER, until.to_le_bytes().to_vec());
                }
            }
            Msg::Dismiss => self.dialog = None,
            Msg::Draft(t) => self.draft = t,
            Msg::AskTtl => {
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Ttl);
                }
            }
            Msg::Ttl(i) => {
                if i < data::TTL_MILLIS.len() && self.dialog == Some(Dialog::Ttl) {
                    self.ttl = i;
                    self.dialog = None;
                }
            }
            Msg::Send => {
                let Screen::Chat { id, .. } = &self.screen else {
                    return;
                };
                if self.sending.is_some() {
                    return;
                }
                let text = self.draft.trim();
                if text.is_empty() {
                    return;
                }
                if text.len() > data::MAX_BODY_BYTES {
                    toast(ctx, data::TOO_LONG);
                    return;
                }
                if !matches!(self.link, Link::Ready(_)) {
                    toast(ctx, data::SERVICE_UNAVAILABLE);
                    return;
                }
                let mut args = Vec::with_capacity(10 + id.len() + text.len());
                args.extend_from_slice(&(id.len() as u16).to_le_bytes());
                args.extend_from_slice(id.as_bytes());
                args.extend_from_slice(&data::TTL_MILLIS[self.ttl].to_le_bytes());
                args.extend_from_slice(text.as_bytes());
                self.sends += 1;
                self.sending = Some(self.draft.clone());
                ctx.call(action::SEND, args, |r| Some(Msg::Sent(r)));
            }
            Msg::Sent(r) => {
                let sent = self.sending.take();
                match r {
                    CallResult::Ok(b) if b.first() == Some(&0) => {
                        // Como la app Java: el campo se vacía al enviar (si
                        // no se escribió nada más mientras tanto).
                        if sent.as_deref() == Some(self.draft.as_str()) {
                            self.draft.clear();
                        }
                    }
                    CallResult::Ok(b) if b.first() == Some(&1) => {
                        let reason = String::from_utf8_lossy(&b[1..]).into_owned();
                        toast(ctx, &data::send_error(&reason));
                    }
                    _ => toast(ctx, data::SERVICE_UNAVAILABLE),
                }
            }
            Msg::CloseChat => self.close_chat(),
            Msg::Done => {}
        }
        let before = self.rows.len();
        self.refresh_lines();
        // La lista se queda abajo cuando llegan mensajes, como el ListView de
        // la app Java (stackFromBottom con transcriptMode normal).
        if self.rows.len() > before && matches!(self.screen, Screen::Chat { .. }) {
            ctx.scroll_to_item("messages", self.rows.len() - 1, 0);
        }
        self.requests = self.needed_formats();
    }

    fn save(&self) -> Option<Vec<u8>> {
        Some(encode_saved(self))
    }

    fn back(&self) -> Option<Msg> {
        matches!(self.screen, Screen::Chat { .. }).then_some(Msg::CloseChat)
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        match &self.screen {
            Screen::Home => self.home(ui),
            Screen::Chat { nick, .. } => self.chat(ui, nick),
        }
        self.dialogs(ui);
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        let mut subs = vec![
            Subscription::platform("state", STATE_SOURCE, Vec::new(), |ev| Some(Msg::State(ev))),
            Subscription::platform(
                "permissions",
                platform::PERMISSION_RESULT,
                Vec::new(),
                |ev| Some(Msg::PermissionResult(ev)),
            ),
            // Siempre abierta: la imagen puede llegar tras la muerte del
            // proceso, antes de la primera instantánea.
            Subscription::platform("document", platform::DOCUMENT, Vec::new(), |ev| {
                Some(Msg::Document(ev))
            }),
            Subscription::platform(
                "formats",
                platform::FORMAT,
                platform::formats(&self.requests),
                |ev| Some(Msg::Formatted(ev)),
            ),
        ];
        if let Screen::Chat { id, .. } = &self.screen {
            subs.push(Subscription::platform(
                "conversation",
                CONVERSATION_SOURCE,
                id.as_bytes().to_vec(),
                |ev| Some(Msg::History(ev)),
            ));
        }
        subs
    }
}

/// Título de sección (`textAppearanceLarge` en la app Java).
fn section(ui: &mut Ui<Msg>, key: &'static str, text: &str, top: f32) {
    ui.text(key, text)
        .style(TextStyle::Title)
        .heading()
        .test_tag(key)
        .modifier(
            Modifier::new()
                .fill_max_width()
                .padding_each(0.0, top, 0.0, 0.0),
        );
}

/// Dos botones del mismo ancho (`layout_weight="1"`).
fn button_pair(
    ui: &mut Ui<Msg>,
    key: &'static str,
    a: (&'static str, &str, Msg),
    b: (&'static str, &str, Msg),
) {
    ui.row(key, |ui| {
        for (tag, label, msg) in [a, b] {
            ui.button(tag, label, msg)
                .modifier(Modifier::new().weight(1.0))
                .test_tag(tag);
        }
    })
    .modifier(Modifier::new().fill_max_width())
    .arrangement(Arrangement::SpacedBy(dp(8.0)));
}

impl Mesh {
    fn home(&self, ui: &mut Ui<Msg>) {
        let snapshot = self.snapshot();
        ui.vertical_scroll("screen", |ui| {
            let status = match (&self.link, snapshot) {
                (Link::Lost(_), _) => Some(data::SERVICE_UNAVAILABLE),
                (Link::Ready(s), _) if !s.status.permissions => Some(data::PERMISSIONS_NEEDED),
                _ => None,
            };
            if let Some(s) = status {
                ui.text("status", s)
                    .live_region()
                    .test_tag("status")
                    .modifier(
                        Modifier::new()
                            .fill_max_width()
                            .padding_each(0.0, 0.0, 0.0, 8.0),
                    );
            }
            ui.text("warning", data::WARNING)
                .style(TextStyle::BodyMedium)
                .test_tag("warning")
                .modifier(
                    Modifier::new()
                        .fill_max_width()
                        .padding_each(0.0, 0.0, 0.0, 16.0),
                );
            section(ui, "my-card", data::MY_CARD, 0.0);
            ui.text(
                "fingerprint",
                snapshot
                    .map(|s| data::fingerprint_line(&data::group(&s.fingerprint)))
                    .unwrap_or_default(),
            )
            .style(TextStyle::BodyMedium)
            .monospace()
            .test_tag("fingerprint")
            .modifier(Modifier::new().fill_max_width().padding_xy(0.0, 4.0));
            button_pair(
                ui,
                "card-actions",
                ("show-qr", data::SHOW_QR, Msg::ShowQr),
                ("copy-card", data::COPY_CARD, Msg::CopyCard),
            );
            section(ui, "add-title", data::ADD_CONTACT, 16.0);
            button_pair(
                ui,
                "add-actions",
                ("add-image", data::ADD_FROM_IMAGE, Msg::PickImage),
                ("add-text", data::ADD_FROM_TEXT, Msg::PasteCard),
            );
            section(ui, "contacts-title", data::CONTACTS, 16.0);
            ui.column("contacts", |ui| {
                let contacts = snapshot.map(|s| s.contacts.as_slice()).unwrap_or_default();
                if contacts.is_empty() && snapshot.is_some() {
                    ui.text("no-contacts", data::NO_CONTACTS)
                        .test_tag("no-contacts");
                }
                for c in contacts {
                    contact_row(ui, c);
                }
            })
            .modifier(Modifier::new().fill_max_width())
            .test_tag("contacts");
            ui.switch(
                "relay",
                data::RELAY_TITLE,
                snapshot.is_some_and(|s| s.queue.relaying),
                Msg::Relay,
            )
            .modifier(
                Modifier::new()
                    .fill_max_width()
                    .padding_each(0.0, 16.0, 0.0, 0.0),
            )
            .test_tag("relay");
            ui.text("relay-text", self.lines.relay.as_str())
                .style(TextStyle::BodyMedium)
                .test_tag("relay-text")
                .modifier(Modifier::new().fill_max_width());
            ui.button("discovery", self.lines.discovery.as_str(), Msg::Discover)
                .modifier(
                    Modifier::new()
                        .fill_max_width()
                        .padding_each(0.0, 8.0, 0.0, 0.0),
                )
                .test_tag("discovery");
            ui.text("queue", self.lines.queue.as_str())
                .style(TextStyle::BodyMedium)
                .test_tag("queue")
                .modifier(
                    Modifier::new()
                        .fill_max_width()
                        .padding_each(0.0, 8.0, 0.0, 0.0),
                );
            ui.button("purge", data::PURGE_QUEUE, Msg::AskPurge)
                .test_tag("purge");
        })
        .modifier(Modifier::new().fill_max_size().padding(16.0))
        .arrangement(Arrangement::SpacedBy(dp(4.0)));
    }

    fn chat(&self, ui: &mut Ui<Msg>, nick: &str) {
        ui.column("chat", |ui| {
            ui.text("nick", nick)
                .style(TextStyle::Title)
                .heading()
                .test_tag("nick")
                .modifier(Modifier::new().fill_max_width().padding_xy(8.0, 8.0));
            let keys: std::rc::Rc<[u64]> = self.rows.iter().map(|r| r.key).collect();
            ui.lazy_column("messages", keys, |ui, i| {
                let row = &self.rows[i];
                ui.text(row.key, row.text.as_str())
                    .test_tag("message")
                    .modifier(Modifier::new().fill_max_width().padding_xy(8.0, 12.0));
            })
            .modifier(Modifier::new().fill_max_width().weight(1.0))
            .test_tag("messages");
            ui.row("ttl-row", |ui| {
                ui.text("ttl-label", data::TTL_LABEL)
                    .modifier(Modifier::new().padding_xy(8.0, 0.0));
                ui.button("ttl", data::TTL_NAMES[self.ttl], Msg::AskTtl)
                    .text_button()
                    .test_tag("ttl");
            })
            .vertical(Vertical::CenterVertically)
            .modifier(Modifier::new().fill_max_width());
            ui.row("compose", |ui| {
                ui.text_field("input", self.draft.as_str(), Msg::Draft)
                    .placeholder(data::MESSAGE_HINT)
                    .keyboard(KeyboardOptions {
                        capitalization: Capitalization::Sentences,
                        auto_correct: false,
                        ime_action: ImeAction::Default,
                        single_line: false,
                        ..KeyboardOptions::default()
                    })
                    .max_lines(4)
                    .test_tag("input")
                    .modifier(Modifier::new().weight(1.0));
                ui.button("send", data::SEND, Msg::Send).test_tag("send");
            })
            .vertical(Vertical::CenterVertically)
            .arrangement(Arrangement::SpacedBy(dp(8.0)))
            .modifier(Modifier::new().fill_max_width());
        })
        .modifier(Modifier::new().fill_max_size().padding(8.0));
    }

    fn dialogs(&self, ui: &mut Ui<Msg>) {
        let Some(d) = &self.dialog else {
            return;
        };
        let cancel = || DialogButton::new(data::CANCEL, Msg::Dismiss).test_tag("dismiss");
        match d {
            Dialog::Qr => {
                let (Some(s), Some((_, image))) = (self.snapshot(), &self.qr) else {
                    return;
                };
                let fingerprint = data::fingerprint_line(&data::group(&s.fingerprint));
                let image = image.clone();
                ui.alert_dialog(
                    "qr",
                    AlertDialog::new(
                        Msg::Dismiss,
                        DialogButton::new(data::OK, Msg::Dismiss).test_tag("confirm"),
                    )
                    .title(data::MY_CARD)
                    .content(move |ui| {
                        ui.column("qr-content", move |ui| {
                            ui.text("qr-fingerprint", fingerprint)
                                .style(TextStyle::BodyMedium)
                                .color_role(ColorRole::OnSurfaceVariant)
                                .monospace()
                                .test_tag("dialog-text");
                            if let Some(src) = image {
                                ui.image("qr", src)
                                    .description(data::MY_CARD)
                                    .test_tag("qr")
                                    .modifier(Modifier::new().fill_max_width().aspect_ratio(1.0));
                            }
                        })
                        .arrangement(Arrangement::SpacedBy(dp(16.0)));
                    })
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
            Dialog::Paste(text) => {
                let text = text.clone();
                ui.alert_dialog(
                    "paste",
                    AlertDialog::new(
                        Msg::Dismiss,
                        DialogButton::new(data::OK, Msg::PasteConfirm).test_tag("confirm"),
                    )
                    .dismiss_button(cancel())
                    .title(data::ADD_FROM_TEXT)
                    .content(move |ui| {
                        ui.text_field("paste-field", text, Msg::PasteText)
                            .placeholder(data::PASTE_HINT)
                            .keyboard(KeyboardOptions {
                                single_line: false,
                                ..KeyboardOptions::default()
                            })
                            .test_tag("paste-field")
                            .modifier(Modifier::new().fill_max_width());
                    })
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
            Dialog::KeyChanged(_) => {
                ui.alert_dialog(
                    "key-changed",
                    AlertDialog::new(
                        Msg::Dismiss,
                        DialogButton::new(data::ADD_AS_NEW, Msg::AddAsNew).test_tag("confirm"),
                    )
                    .dismiss_button(cancel())
                    .text(format!(
                        "{}\n\n{}",
                        data::ADD_KEY_CHANGED,
                        data::ADD_SAME_NAME
                    ))
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
            Dialog::Identity {
                nick, fingerprint, ..
            } => {
                ui.alert_dialog(
                    "identity",
                    AlertDialog::new(
                        Msg::Dismiss,
                        DialogButton::new(data::CONFIRM_IDENTITY, Msg::ConfirmIdentity)
                            .test_tag("confirm"),
                    )
                    .dismiss_button(cancel())
                    .title(data::CONFIRM_IDENTITY)
                    .text(data::confirm_identity_text(nick, &data::group(fingerprint)))
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
            Dialog::Revoke { nick, .. } => {
                ui.alert_dialog(
                    "revoke",
                    AlertDialog::new(
                        Msg::Dismiss,
                        DialogButton::new(data::REVOKE, Msg::Revoke).test_tag("confirm"),
                    )
                    .dismiss_button(cancel())
                    .text(data::revoke_confirm(nick))
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
            Dialog::Ttl => {
                let ttl = self.ttl;
                ui.alert_dialog(
                    "ttl-dialog",
                    AlertDialog::new(
                        Msg::Dismiss,
                        DialogButton::new(data::CANCEL, Msg::Dismiss).test_tag("dismiss"),
                    )
                    .title(data::TTL_LABEL)
                    .content(move |ui| {
                        ui.column("ttl-options", move |ui| {
                            for (i, name) in data::TTL_NAMES.iter().enumerate() {
                                // Fila de 56 dp, como Row(Modifier.selectable(...)).
                                ui.radio(i as u64, *name, ttl == i, Msg::Ttl(i))
                                    .modifier(Modifier::new().fill_max_width().height(56.0))
                                    .test_tag(format!("ttl-{i}"));
                            }
                        })
                        .selectable_group()
                        .modifier(Modifier::new().fill_max_width());
                    })
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
            Dialog::Purge => {
                ui.alert_dialog(
                    "purge",
                    AlertDialog::new(
                        Msg::Dismiss,
                        DialogButton::new(data::YES, Msg::Purge).test_tag("confirm"),
                    )
                    .dismiss_button(cancel())
                    .text(data::PURGE_CONFIRM)
                    .test_tags("dialog-title", "dialog-text"),
                );
            }
        }
    }
}

/// Fila de un contacto: pulsar abre la conversación (o pide aceptar las
/// claves nuevas) y mantener pulsado pide revocarlo, como la app Java.
fn contact_row(ui: &mut Ui<Msg>, c: &Contact) {
    let state = if c.changed {
        data::IDENTITY_CHANGED
    } else if c.present {
        data::PRESENT
    } else {
        data::ABSENT
    };
    ui.text(c.id.clone(), data::contact_line(&c.nickname, state))
        .on_click(Msg::Open(c.id.clone()))
        .on_long_click(Msg::AskRevoke(c.id.clone()))
        .long_click_label(data::REVOKE)
        .test_tag(format!("contact-{}", c.nickname))
        .modifier(Modifier::new().fill_max_width().padding_xy(0.0, 12.0));
}

/// Tarjeta como imagen de un bit por módulo con su margen (`Qr.encode`:
/// corrección M y margen 2). `None` si no cabe en un QR.
pub fn qr_image(url: &str) -> Option<String> {
    let code = unbound_qr::encode(url, unbound_qr::EcLevel::M).ok()?;
    let size = code.size_with_margin(QR_MARGIN);
    Some(platform::mono_image(size, size, |x, y| {
        code.dark_with_margin(QR_MARGIN, x, y)
    }))
}

unbound_ui_android::export_app!(Mesh);

#[cfg(test)]
mod tests;
