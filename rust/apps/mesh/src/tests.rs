//! Pruebas con un anfitrión falso: qué llamadas hace la pantalla y qué
//! muestra, frente a lo que hace la app Java con los mismos datos.

use super::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use unbound_ui::{Env, EventKind, Executor, HostSink, Runtime};

#[derive(Default)]
struct Host {
    /// Suscripciones vivas: id, fuente y argumentos.
    subs: Vec<(u64, String, Vec<u8>)>,
    calls: Vec<(u64, String, Vec<u8>)>,
}
struct Sink(Rc<RefCell<Host>>);
impl HostSink for Sink {
    fn apply(&mut self, _b: Vec<u8>) {}
    fn subscribe(&mut self, id: u64, source: &str, args: &[u8]) {
        self.0
            .borrow_mut()
            .subs
            .push((id, source.to_string(), args.to_vec()));
    }
    fn unsubscribe(&mut self, id: u64) {
        self.0.borrow_mut().subs.retain(|s| s.0 != id);
    }
    fn call(&mut self, id: u64, target: &str, args: &[u8]) {
        self.0
            .borrow_mut()
            .calls
            .push((id, target.to_string(), args.to_vec()));
    }
}
/// Ejecuta las tareas en el acto (la lectura del QR); su resultado llega al
/// reductor con `rt.drain()`, como cuando el anfitrión despierta el motor.
struct Inline;
impl Executor for Inline {
    fn execute(&self, job: Box<dyn FnOnce() + Send>) {
        job()
    }
}

struct T {
    rt: Runtime<Mesh>,
    host: Rc<RefCell<Host>>,
}

fn start_with(saved: Option<&[u8]>, sdk: u32) -> T {
    let host = Rc::new(RefCell::new(Host::default()));
    let env = Env {
        sdk_int: sdk,
        ..Env::default()
    };
    let rt = Runtime::with_env(
        env,
        saved,
        Box::new(Sink(host.clone())),
        Arc::new(Inline),
        Arc::new(|| {}),
    );
    T { rt, host }
}

fn start() -> T {
    start_with(None, 35)
}

const FP: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const URL: &str = "neomambi://contact?p=0011223344556677&f=00112233";

fn snapshot_bytes(contacts: &str, queue: &str, status: &str) -> Vec<u8> {
    let mut b = vec![1u8];
    for s in [URL, FP, contacts, queue, status] {
        b.extend_from_slice(&(s.len() as u32).to_le_bytes());
        b.extend_from_slice(s.as_bytes());
    }
    b
}

const ANA: &str = r#"{"id":"aa01","nickname":"Ana","status":"VERIFIED","present":true}"#;
const LUIS: &str = r#"{"id":"bb02","nickname":"Luis","status":"IDENTITY_CHANGED","pendingFingerprint":"ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100","present":false}"#;
const QUEUE: &str = r#"{"ownItems":2,"relayItems":1,"totalBytes":1536,"relaying":false}"#;
const STATUS: &str = r#"{"permissions":true,"discoveryActive":false,"discoveryUntil":0}"#;

impl T {
    fn sub(&self, source: &str) -> u64 {
        self.host
            .borrow()
            .subs
            .iter()
            .rev()
            .find(|s| s.1 == source)
            .unwrap_or_else(|| panic!("sin suscripción a {source}"))
            .0
    }

    fn sub_args(&self, source: &str) -> Vec<u8> {
        self.host
            .borrow()
            .subs
            .iter()
            .rev()
            .find(|s| s.1 == source)
            .expect("suscripción")
            .2
            .clone()
    }

    fn has_sub(&self, source: &str) -> bool {
        self.host.borrow().subs.iter().any(|s| s.1 == source)
    }

    fn calls(&self, target: &str) -> Vec<(u64, Vec<u8>)> {
        self.host
            .borrow()
            .calls
            .iter()
            .filter(|c| c.1 == target)
            .map(|c| (c.0, c.2.clone()))
            .collect()
    }

    fn last_call(&self, target: &str) -> (u64, Vec<u8>) {
        self.calls(target)
            .pop()
            .unwrap_or_else(|| panic!("sin llamada a {target}"))
    }

    fn toasts(&self) -> Vec<String> {
        self.calls(platform::TOAST)
            .into_iter()
            .map(|(_, a)| {
                assert_eq!(a[0], 1, "la app Java usa LENGTH_LONG");
                String::from_utf8(a[1..].to_vec()).expect("utf8")
            })
            .collect()
    }

    fn state(&mut self, contacts: &str, queue: &str, status: &str) {
        let id = self.sub(STATE_SOURCE);
        self.rt.platform_event(
            id,
            PlatformEvent::Data(snapshot_bytes(contacts, queue, status)),
        );
    }

    fn ready(&mut self) {
        self.state(&format!("[{ANA},{LUIS}]"), QUEUE, STATUS);
    }

    /// Responde a la fuente de formatos con un texto por petición.
    fn format(&mut self, f: impl Fn(&Format) -> String) {
        let id = self.sub(platform::FORMAT);
        let texts: Vec<String> = self.rt.app().requests.iter().map(f).collect();
        let mut b = vec![1u8];
        b.extend_from_slice(&(texts.len() as u16).to_le_bytes());
        for t in &texts {
            b.extend_from_slice(&(t.len() as u16).to_le_bytes());
            b.extend_from_slice(t.as_bytes());
        }
        self.rt.platform_event(id, PlatformEvent::Data(b));
    }

    fn android_formats(&mut self) {
        self.format(|f| match f {
            Format::ShortFileSize(2097152) => "2,1 MB".to_string(),
            Format::ShortFileSize(b) => format!("{b} B"),
            Format::Time(t) => format!("t{t}"),
        });
    }

    fn tap(&mut self, tag: &str) {
        let id = self
            .rt
            .tree()
            .find_by_tag(tag)
            .unwrap_or_else(|| panic!("sin {tag}"));
        self.rt.event(id.to_u64(), EventKind::Click);
    }

    fn long_tap(&mut self, tag: &str) {
        let id = self.rt.tree().find_by_tag(tag).expect(tag);
        self.rt.event(id.to_u64(), EventKind::LongClick);
    }

    fn type_in(&mut self, tag: &str, text: &str) {
        let id = self.rt.tree().find_by_tag(tag).expect(tag);
        self.rt
            .event(id.to_u64(), EventKind::TextChanged(text.to_string()));
    }

    fn text(&self, tag: &str) -> String {
        let id = self
            .rt
            .tree()
            .find_by_tag(tag)
            .unwrap_or_else(|| panic!("sin {tag}"));
        self.rt.tree().props(id).expect("props").text.clone()
    }

    fn reply(&mut self, target: &str, result: CallResult) {
        let (id, _) = self.last_call(target);
        self.rt.call_result(id, result);
    }

    fn open_ana(&mut self) {
        self.ready();
        self.tap("contact-Ana");
        assert_eq!(
            self.rt.app().screen,
            Screen::Chat {
                id: "aa01".into(),
                nick: "Ana".into()
            }
        );
    }

    fn history(&mut self, json: &str) {
        let id = self.sub(CONVERSATION_SOURCE);
        let mut b = vec![1u8];
        b.extend_from_slice(json.as_bytes());
        self.rt.platform_event(id, PlatformEvent::Data(b));
    }
}

#[test]
fn permissions_follow_mesh_activity_request_needed() {
    let t = start_with(None, 35);
    let (_, args) = t.last_call(platform::REQUEST_PERMISSIONS);
    assert_eq!(
        args,
        platform::request_permissions(&[
            "android.permission.BLUETOOTH_SCAN",
            "android.permission.BLUETOOTH_CONNECT",
            "android.permission.BLUETOOTH_ADVERTISE",
            "android.permission.POST_NOTIFICATIONS",
        ])
    );
    // Primero los permisos y después el servicio, como en onCreate.
    let order: Vec<String> = t.host.borrow().calls.iter().map(|c| c.1.clone()).collect();
    assert_eq!(order, [platform::REQUEST_PERMISSIONS, action::START]);
    assert_eq!(needed_permissions(31).len(), 3);
    assert_eq!(
        needed_permissions(30),
        ["android.permission.ACCESS_FINE_LOCATION"]
    );
    assert_eq!(needed_permissions(26).len(), 1);
}

#[test]
fn only_a_real_permission_result_restarts_transports() {
    let mut t = start();
    t.reply(platform::REQUEST_PERMISSIONS, CallResult::Ok(vec![1, 0]));
    assert!(t.calls(action::PERMISSIONS_CHANGED).is_empty());
    let id = t.sub(platform::PERMISSION_RESULT);
    // Concedidos o no, como onRequestPermissionsResult.
    t.rt.platform_event(id, PlatformEvent::Data(vec![1, 1, 0, 0, 1, 0, b'x']));
    t.rt.platform_event(id, PlatformEvent::Data(vec![1, 0, 0]));
    assert_eq!(t.calls(action::PERMISSIONS_CHANGED).len(), 2);
    t.rt.platform_event(id, PlatformEvent::Data(vec![9]));
    assert_eq!(t.calls(action::PERMISSIONS_CHANGED).len(), 2, "ilegible");
}

#[test]
fn home_shows_the_service_data_with_android_texts() {
    let mut t = start();
    assert!(t.rt.tree().find_by_tag("no-contacts").is_none());
    t.ready();
    assert_eq!(
        t.text("fingerprint"),
        "Huella: 0011 2233 4455 6677 8899 aabb ccdd eeff\n0011 2233 4455 6677 8899 aabb ccdd eeff"
    );
    assert_eq!(t.text("contact-Ana"), "Ana · cerca");
    assert_eq!(
        t.text("contact-Luis"),
        "Luis · IDENTIDAD CAMBIADA: verificar de nuevo"
    );
    assert!(t.rt.tree().find_by_tag("status").is_none());
    // Sin los textos de Android, las líneas no se ven a medias.
    assert_eq!(t.text("queue"), "");
    assert_eq!(t.text("relay-text"), "");
    assert_eq!(
        t.rt.app().requests,
        [Format::ShortFileSize(2097152), Format::ShortFileSize(1536)]
    );
    t.android_formats();
    assert_eq!(t.text("queue"), "Cola: 2 propios, 1 de otros, 1536 B");
    assert!(
        t.text("relay-text")
            .starts_with("Guarda hasta 2,1 MB de mensajes")
    );
    assert_eq!(t.text("discovery"), "Hacerme visible 10 minutos");
}

#[test]
fn a_line_changes_only_when_its_texts_arrived() {
    let mut t = start();
    t.ready();
    t.android_formats();
    let before = t.sub_args(platform::FORMAT);
    t.state(
        &format!("[{ANA}]"),
        r#"{"ownItems":3,"relayItems":1,"totalBytes":2048,"relaying":false}"#,
        STATUS,
    );
    assert_ne!(t.sub_args(platform::FORMAT), before, "pide el tamaño nuevo");
    assert_eq!(t.text("queue"), "Cola: 2 propios, 1 de otros, 1536 B");
    t.android_formats();
    assert_eq!(t.text("queue"), "Cola: 3 propios, 1 de otros, 2048 B");
}

#[test]
fn discovery_shows_the_deadline_while_active() {
    let mut t = start();
    let until = now_ms() + 600_000;
    t.state(
        "[]",
        QUEUE,
        &format!(r#"{{"permissions":true,"discoveryActive":true,"discoveryUntil":{until}}}"#),
    );
    assert!(t.rt.app().requests.contains(&Format::Time(until)));
    t.format(|f| match f {
        Format::Time(_) => "13:05".to_string(),
        _ => "x".to_string(),
    });
    assert_eq!(t.text("discovery"), "Visible hasta 13:05");
    assert_eq!(
        t.text("no-contacts"),
        "Aún no hay contactos. Escanea en persona la tarjeta de la otra persona y compara la huella."
    );
    t.tap("discovery");
    let (_, args) = t.last_call(action::DISCOVER);
    let asked = i64::from_le_bytes(args.try_into().expect("i64"));
    assert!((asked - (now_ms() + 600_000)).abs() < 5_000);
    // Vencido: vuelve el texto del botón.
    t.state(
        "[]",
        QUEUE,
        r#"{"permissions":true,"discoveryActive":false,"discoveryUntil":5}"#,
    );
    assert_eq!(t.text("discovery"), "Hacerme visible 10 minutos");
}

#[test]
fn status_line_matches_the_java_refresh() {
    let mut t = start();
    t.state("[]", QUEUE, r#"{"permissions":false}"#);
    assert_eq!(
        t.text("status"),
        "Sin permiso de dispositivos cercanos la malla no puede usar Bluetooth."
    );
    let id = t.sub(STATE_SOURCE);
    t.rt.platform_event(id, PlatformEvent::Lost);
    assert_eq!(t.text("status"), "Servicio de malla no disponible.");
    // Lo último que se vio sigue ahí, como en la app Java.
    assert!(t.text("fingerprint").starts_with("Huella: 0011"));
}

#[test]
fn relay_asks_two_megabytes_for_a_day() {
    let mut t = start();
    t.tap("relay");
    assert!(
        t.calls(action::RELAY).is_empty(),
        "sin servicio no hace nada"
    );
    t.ready();
    let id = t.rt.tree().find_by_tag("relay").expect("relay");
    t.rt.event(id.to_u64(), EventKind::Toggle(true));
    let (_, a) = t.last_call(action::RELAY);
    assert_eq!(a[0], 1);
    assert_eq!(
        i64::from_le_bytes(a[1..9].try_into().unwrap()),
        2 * 1024 * 1024
    );
    let expires = i64::from_le_bytes(a[9..17].try_into().unwrap());
    assert!((expires - (now_ms() + 86_400_000)).abs() < 5_000);
    // El interruptor sigue al servicio, no al toque.
    let props = t.rt.tree().props(id).unwrap();
    assert!(!props.checked);
}

#[test]
fn contact_opens_the_conversation_and_back_returns() {
    let mut t = start();
    t.open_ana();
    assert_eq!(t.sub_args(CONVERSATION_SOURCE), b"aa01");
    assert_eq!(t.text("nick"), "Ana");
    assert_eq!(t.rt.app().back(), Some(Msg::CloseChat));
    t.rt.back();
    assert_eq!(t.rt.app().screen, Screen::Home);
    assert!(!t.has_sub(CONVERSATION_SOURCE));
    assert_eq!(t.rt.app().back(), None);
}

#[test]
fn conversation_rows_match_conversation_activity() {
    let mut t = start();
    t.open_ana();
    t.history(
        r#"[{"id":"0123456789abcdef0000","out":true,"text":"hola","at":1000,"state":2},
            {"id":"fedcba98765432100000","out":false,"text":"¿qué tal?","at":2000,"state":0}]"#,
    );
    assert!(t.rt.app().rows.is_empty(), "sin horas aún");
    assert_eq!(
        t.rt.app().requests,
        [Format::Time(1000), Format::Time(2000)]
    );
    t.format(|f| match f {
        Format::Time(1000) => "9:00".into(),
        _ => "9:01".into(),
    });
    let rows: Vec<&str> = t.rt.app().rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        rows,
        [
            "9:00 · Tú: hola\n    Aceptado por un vecino (no entregado)",
            "9:01 · Ana: ¿qué tal?"
        ]
    );
    assert_eq!(t.rt.app().rows[0].key, 0x0123_4567_89ab_cdef);
}

#[test]
fn identity_change_asks_before_accepting_keys() {
    let mut t = start();
    t.ready();
    t.tap("contact-Luis");
    assert_eq!(t.rt.app().screen, Screen::Home);
    assert_eq!(t.text("dialog-title"), "Aceptar claves nuevas");
    assert!(
        t.text("dialog-text")
            .starts_with("Luis presenta claves nuevas.\n\nHuella nueva:\nffee ddcc")
    );
    t.tap("confirm");
    assert_eq!(t.last_call(action::CONFIRM_IDENTITY).1, b"bb02");
    assert_eq!(t.rt.app().dialog, None);
    t.tap("contact-Luis");
    t.tap("dismiss");
    assert_eq!(t.calls(action::CONFIRM_IDENTITY).len(), 1);
}

#[test]
fn long_press_revokes_after_confirming() {
    let mut t = start();
    t.ready();
    t.long_tap("contact-Ana");
    assert_eq!(
        t.text("dialog-text"),
        "¿Revocar a Ana? Se cancelan sus sesiones y los mensajes pendientes para esa persona."
    );
    t.tap("confirm");
    assert_eq!(t.rt.app().dialog, None);
    let revokes = t.calls(action::REVOKE);
    assert_eq!(revokes.len(), 1);
    assert_eq!(revokes[0].1, b"aa01");
}

#[test]
fn purge_needs_a_yes() {
    let mut t = start();
    t.ready();
    t.tap("purge");
    t.tap("dismiss");
    assert!(t.calls(action::PURGE).is_empty());
    t.tap("purge");
    assert_eq!(
        t.text("dialog-text"),
        "¿Borrar todos los mensajes pendientes, propios y de otros? No se puede deshacer."
    );
    t.tap("confirm");
    assert_eq!(t.calls(action::PURGE).len(), 1);
}

#[test]
fn pasted_card_is_added_with_the_java_messages() {
    let mut t = start();
    t.ready();
    t.tap("add-text");
    t.reply(
        platform::CLIPBOARD_READ,
        CallResult::Ok(b"\x01otra cosa".to_vec()),
    );
    assert_eq!(t.rt.app().dialog, Some(Dialog::Paste(String::new())));
    t.tap("dismiss");
    t.tap("add-text");
    let card = format!("{URL}&n=Ana");
    let mut clip = vec![1u8];
    clip.extend_from_slice(card.as_bytes());
    t.reply(platform::CLIPBOARD_READ, CallResult::Ok(clip));
    assert_eq!(t.rt.app().dialog, Some(Dialog::Paste(card.clone())));
    t.type_in("paste-field", &format!("  {card}\n"));
    t.tap("confirm");
    let (_, args) = t.last_call(action::ADD_CONTACT);
    assert_eq!(args[0], 0);
    assert_eq!(&args[1..], card.as_bytes());
    for (i, (code, text)) in [
        (0, "Contacto añadido"),
        (1, "Ya era un contacto"),
        (4, "Es tu propia tarjeta"),
        (2, "La tarjeta no es válida"),
        (77, "La tarjeta no es válida"),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            t.tap("add-text");
            t.reply(platform::CLIPBOARD_READ, CallResult::Ok(vec![0]));
            t.type_in("paste-field", &card);
            t.tap("confirm");
        }
        t.reply(
            action::ADD_CONTACT,
            CallResult::Ok(i32::to_le_bytes(code).to_vec()),
        );
        assert_eq!(t.toasts().last().map(String::as_str), Some(text));
        assert_eq!(t.toasts().len(), i + 1);
    }
    assert_eq!(t.calls(action::ADD_CONTACT).len(), 5);
}

#[test]
fn changed_keys_ask_whether_it_is_another_person() {
    let mut t = start();
    t.ready();
    t.tap("add-text");
    t.reply(platform::CLIPBOARD_READ, CallResult::Ok(vec![0]));
    t.type_in("paste-field", URL);
    t.tap("confirm");
    t.reply(
        action::ADD_CONTACT,
        CallResult::Ok(3i32.to_le_bytes().to_vec()),
    );
    assert!(t.toasts().is_empty(), "sin aviso: pregunta");
    assert_eq!(
        t.text("dialog-text"),
        "Ese contacto tiene ahora otras claves: compara la huella antes de aceptar\n\nYa hay un contacto con ese nombre. ¿Es otra persona?"
    );
    t.tap("confirm");
    let (_, args) = t.last_call(action::ADD_CONTACT);
    assert_eq!(args[0], 1, "addContactAsNew");
    assert_eq!(&args[1..], URL.as_bytes());
    assert_eq!(t.rt.app().adds, 2);
}

#[test]
fn image_card_goes_through_the_picker_and_the_decoder() {
    let mut t = start();
    t.ready();
    t.tap("add-image");
    t.tap("add-image");
    let opens = t.calls(platform::OPEN_DOCUMENT);
    assert_eq!(opens.len(), 1, "un solo selector");
    assert_eq!(opens[0].1, platform::open_document_of(MAX_IMAGE, "image/*"));
    let doc = t.sub(platform::DOCUMENT);
    t.rt.platform_event(doc, PlatformEvent::Data(vec![1, 0, 0xff, 0xd8]));
    assert_eq!(t.last_call(action::IMAGE_PIXELS).1, [0xff, 0xd8]);
    t.reply(action::IMAGE_PIXELS, CallResult::Ok(card_pixels(URL, 4)));
    t.rt.drain();
    assert_eq!(&t.last_call(action::ADD_CONTACT).1[1..], URL.as_bytes());
    let adds = t.calls(action::ADD_CONTACT).len();
    // Sin QR, ilegible, tamaño que no cuadra, imagen enorme: el aviso de la
    // app Java. Cancelar el selector no avisa.
    let blank = {
        let mut b = vec![1u8];
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&30u32.to_le_bytes());
        b.extend(std::iter::repeat_n(0xffu8, 40 * 30 * 4));
        b
    };
    let mut short = blank.clone();
    short.pop();
    for reply in [blank, Vec::new(), short] {
        t.tap("add-image");
        t.rt.platform_event(doc, PlatformEvent::Data(vec![1, 0, 1]));
        t.reply(action::IMAGE_PIXELS, CallResult::Ok(reply));
        t.rt.drain();
    }
    t.tap("add-image");
    t.rt.platform_event(doc, PlatformEvent::Data(vec![1, 2]));
    t.tap("add-image");
    t.rt.platform_event(doc, PlatformEvent::Data(vec![1, 1]));
    assert_eq!(t.toasts(), [data::NO_QR; 4]);
    assert_eq!(t.calls(action::ADD_CONTACT).len(), adds, "ningún alta más");
}

/// Respuesta de `imagePixels` con la tarjeta dibujada como la app Java
/// (`Qr.encode`: nivel M, margen 2), `module` píxeles por módulo.
fn card_pixels(text: &str, module: usize) -> Vec<u8> {
    let qr = unbound_qr::encode(text, unbound_qr::EcLevel::M).unwrap();
    let side = qr.size_with_margin(2) * module;
    let mut b = vec![1u8];
    b.extend_from_slice(&(side as u32).to_le_bytes());
    b.extend_from_slice(&(side as u32).to_le_bytes());
    for y in 0..side {
        for x in 0..side {
            let dark = qr.dark_with_margin(2, x / module, y / module);
            let argb: u32 = if dark { 0xFF00_0000 } else { 0xFFFF_FFFF };
            b.extend_from_slice(&argb.to_le_bytes());
        }
    }
    b
}

#[test]
fn sending_is_one_call_and_clears_the_field() {
    let mut t = start();
    t.open_ana();
    t.tap("send");
    assert!(t.calls(action::SEND).is_empty(), "vacío");
    t.type_in("input", "   ");
    t.tap("send");
    assert!(t.calls(action::SEND).is_empty(), "solo espacios");
    t.tap("ttl");
    assert_eq!(t.text("dialog-title"), "Caduca en");
    t.tap("ttl-0");
    assert_eq!(t.rt.app().dialog, None, "elegir cierra");
    assert_eq!(t.text("ttl"), "1 hora");
    t.type_in("input", " hola ");
    t.tap("send");
    t.tap("send");
    let sends = t.calls(action::SEND);
    assert_eq!(sends.len(), 1, "un toque, un envío");
    let a = &sends[0].1;
    assert_eq!(u16::from_le_bytes([a[0], a[1]]), 4);
    assert_eq!(&a[2..6], b"aa01");
    assert_eq!(i64::from_le_bytes(a[6..14].try_into().unwrap()), 3_600_000);
    assert_eq!(&a[14..], b"hola");
    let mut ok = vec![0u8];
    ok.extend_from_slice(b"0123456789abcdef0123456789abcdef");
    t.reply(action::SEND, CallResult::Ok(ok));
    assert_eq!(t.rt.app().draft, "");
    // Error del servicio: el motivo, como MeshException.reason.name().
    t.type_in("input", "otra");
    t.tap("send");
    t.reply(action::SEND, CallResult::Ok(b"\x01QUEUE_FULL".to_vec()));
    assert_eq!(t.toasts(), ["No se pudo enviar: QUEUE_FULL"]);
    assert_eq!(t.rt.app().draft, "otra", "no se borra");
    t.tap("send");
    t.reply(action::SEND, CallResult::Unavailable);
    assert_eq!(
        t.toasts().last().unwrap(),
        "Servicio de malla no disponible."
    );
}

#[test]
fn typing_while_sending_is_kept() {
    let mut t = start();
    t.open_ana();
    t.type_in("input", "uno");
    t.tap("send");
    t.type_in("input", "uno dos");
    t.reply(action::SEND, CallResult::Ok(b"\x00id".to_vec()));
    assert_eq!(t.rt.app().draft, "uno dos");
}

#[test]
fn too_long_is_refused_before_calling() {
    let mut t = start();
    t.open_ana();
    t.type_in("input", &"ñ".repeat(8138));
    t.tap("send");
    assert!(t.calls(action::SEND).is_empty());
    assert_eq!(t.toasts(), ["El mensaje es demasiado largo"]);
}

#[test]
fn state_survives_recreation() {
    let mut t = start();
    t.open_ana();
    t.tap("ttl");
    t.tap("ttl-1");
    t.type_in("input", "borrador");
    let saved = t.rt.save().expect("guardado");
    let t2 = start_with(Some(&saved), 35);
    let m = t2.rt.app();
    assert_eq!(
        m.screen,
        Screen::Chat {
            id: "aa01".into(),
            nick: "Ana".into()
        }
    );
    assert_eq!(m.ttl, 1);
    assert_eq!(m.draft, "borrador");
    assert_eq!(t2.sub_args(CONVERSATION_SOURCE), b"aa01");
    // Cada diálogo vuelve con sus datos.
    type Open = fn(&mut T);
    let opens: [(Open, Dialog); 7] = [
        (|t| t.tap("show-qr"), Dialog::Qr),
        (
            |t| {
                t.tap("add-text");
                t.reply(
                    platform::CLIPBOARD_READ,
                    CallResult::Ok(b"\x01neomambi://contact?p=1".to_vec()),
                );
            },
            Dialog::Paste("neomambi://contact?p=1".into()),
        ),
        (
            |t| {
                t.tap("add-text");
                t.reply(platform::CLIPBOARD_READ, CallResult::Ok(vec![0]));
                t.type_in("paste-field", URL);
                t.tap("confirm");
                t.reply(
                    action::ADD_CONTACT,
                    CallResult::Ok(3i32.to_le_bytes().to_vec()),
                );
            },
            Dialog::KeyChanged(URL.into()),
        ),
        (
            |t| t.tap("contact-Luis"),
            Dialog::Identity {
                id: "bb02".into(),
                nick: "Luis".into(),
                fingerprint: "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100"
                    .into(),
            },
        ),
        (
            |t| t.long_tap("contact-Ana"),
            Dialog::Revoke {
                id: "aa01".into(),
                nick: "Ana".into(),
            },
        ),
        (|t| t.tap("purge"), Dialog::Purge),
        (
            |t| {
                t.tap("contact-Ana");
                t.tap("ttl");
            },
            Dialog::Ttl,
        ),
    ];
    for (open, dialog) in opens {
        let mut t = start();
        t.ready();
        open(&mut t);
        assert_eq!(t.rt.app().dialog.as_ref(), Some(&dialog));
        let saved = t.rt.save().expect("guardado");
        let back = start_with(Some(&saved), 35);
        assert_eq!(back.rt.app().dialog, Some(dialog));
    }
    assert_eq!(decode_saved(&[1, 9]), None);
    assert_eq!(decode_saved(&[]), None);
    let mut bad_ttl = saved.clone();
    bad_ttl[1 + 1 + 4 + 4 + 4 + 3] = 7;
    assert_eq!(decode_saved(&bad_ttl), None);
}

#[test]
fn qr_dialog_draws_the_zxing_matrix_with_margin() {
    let mut t = start();
    t.tap("show-qr");
    assert_eq!(t.rt.app().dialog, None, "sin servicio no hay tarjeta");
    t.ready();
    t.tap("show-qr");
    assert_eq!(t.text("dialog-title"), "Mi tarjeta de contacto");
    assert!(t.text("dialog-text").starts_with("Huella: 0011 2233"));
    let id = t.rt.tree().find_by_tag("qr").expect("qr");
    let src =
        t.rt.tree()
            .props(id)
            .unwrap()
            .image
            .clone()
            .expect("imagen");
    let code = unbound_qr::encode(URL, unbound_qr::EcLevel::M).expect("qr");
    let side = code.size_with_margin(2);
    assert!(src.starts_with(&format!("mono:{side}x{side}:")));
    assert_eq!(Some(src), qr_image(URL));
    t.tap("confirm");
    assert_eq!(t.rt.app().dialog, None);
}

#[test]
fn copy_card_puts_the_url_on_the_clipboard() {
    let mut t = start();
    t.tap("copy-card");
    assert!(t.calls(platform::CLIPBOARD_COPY).is_empty());
    t.ready();
    t.tap("copy-card");
    assert_eq!(
        t.last_call(platform::CLIPBOARD_COPY).1,
        platform::clipboard_copy("Mi tarjeta de contacto", URL)
    );
}
