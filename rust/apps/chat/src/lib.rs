//! APP-4 (Parte II §25): redacción y entrega de mensajes.
//!
//! Prueba decisiva: teclado completo (composición, acentos, emoji
//! combinados, árabe, borrado por grafemas y tecla de enviar), recibos
//! idempotentes y reinicio del proceso. Reglas:
//!
//! - El borrador es un campo controlado (`text_field`): la app guarda el texto
//!   y lo conserva la ventana (rotación y muerte del proceso), como
//!   `rememberSaveable`. No se guarda en disco ni se registra.
//! - Los mensajes viven en `files_dir/chat.bin` ([`AtomicFile`] fuera del hilo
//!   de interfaz; solo la última escritura pedida llega al disco). No van en
//!   el estado de la ventana: un estado guardado al pasar a segundo plano
//!   haría retroceder los recibos que llegaron después.
//! - Un único efecto («transport») espera el recibo pendiente más próximo; al
//!   aplicarlo se programa el siguiente. Los recibos son idempotentes
//!   ([`outbox::Outbox::receipt`]).
//! - Igual que la referencia (`tests/reference/chat-compose`).

pub mod outbox;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use outbox::{Message, Outbox};
use unbound_ui::storage::AtomicFile;
use unbound_ui::{
    App, Arrangement, CancelToken, Capitalization, ColorRole, Ctx, ImeAction, KeyboardOptions,
    KeyboardType, Modifier, TextStyle, Ui, Vertical, dp,
};

pub const FILE_NAME: &str = "chat.bin";

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Loaded(Option<Outbox>),
    Draft(String),
    Send,
    Receipt { id: u32, index: u8 },
    Saved(bool),
}

/// Cerrojo de todas las operaciones sobre el archivo de mensajes.
static FILE_LOCK: Mutex<()> = Mutex::new(());

fn file_lock() -> std::sync::MutexGuard<'static, ()> {
    FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lee los mensajes guardados; `None` si no hay o no se entienden.
pub fn read_outbox(path: &std::path::Path) -> Option<Outbox> {
    let _guard = file_lock();
    AtomicFile::new(path)
        .read()
        .ok()
        .flatten()
        .and_then(|b| Outbox::decode(&b))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Descarta las escrituras que ya no son la última pedida.
#[derive(Default)]
struct Saver {
    latest: AtomicU64,
}

pub struct Chat {
    /// `None` mientras se leen los mensajes.
    outbox: Option<Outbox>,
    keys: Rc<[u64]>,
    draft: String,
    pub save_failed: bool,
    file: Option<PathBuf>,
    saver: Arc<Saver>,
}

/// Estado de la ventana: `UCD1` y el borrador en UTF-8.
const SAVE_MAGIC: &[u8; 4] = b"UCD1";

impl Chat {
    pub fn outbox(&self) -> Option<&Outbox> {
        self.outbox.as_ref()
    }

    pub fn draft(&self) -> &str {
        &self.draft
    }

    fn can_send(&self) -> bool {
        self.outbox.is_some() && !self.draft.trim().is_empty()
    }

    fn set_outbox(&mut self, o: Outbox) {
        self.keys = o.messages().iter().map(|m| u64::from(m.id)).collect();
        self.outbox = Some(o);
    }

    fn save(&self, ctx: &mut Ctx<Msg>) {
        let (Some(path), Some(o)) = (self.file.clone(), self.outbox.as_ref()) else {
            return;
        };
        let bytes = o.encode();
        let version = self.saver.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let saver = self.saver.clone();
        ctx.spawn(format!("save-{version}"), move |_t: &CancelToken| {
            let _guard = file_lock();
            if saver.latest.load(Ordering::SeqCst) != version {
                return None;
            }
            Some(Msg::Saved(AtomicFile::new(path).write(&bytes).is_ok()))
        });
    }

    /// Espera el recibo pendiente más próximo (uno solo a la vez).
    fn schedule(&self, ctx: &mut Ctx<Msg>) {
        let Some(due) = self.outbox.as_ref().and_then(Outbox::next_due) else {
            ctx.cancel("transport");
            return;
        };
        ctx.spawn("transport", move |t: &CancelToken| {
            loop {
                if t.is_cancelled() {
                    return None;
                }
                let now = now_ms();
                if now >= due.at_ms {
                    break;
                }
                std::thread::sleep(Duration::from_millis((due.at_ms - now).min(25)));
            }
            Some(Msg::Receipt {
                id: due.id,
                index: due.index,
            })
        });
    }
}

impl App for Chat {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, ctx: &mut Ctx<Msg>) -> Self {
        let draft = saved
            .and_then(|b| b.strip_prefix(SAVE_MAGIC))
            .and_then(|b| String::from_utf8(b.to_vec()).ok())
            .unwrap_or_default();
        let file = ctx.env().files_dir.as_ref().map(|d| d.join(FILE_NAME));
        let mut app = Chat {
            outbox: None,
            keys: Rc::from([]),
            draft,
            save_failed: false,
            file,
            saver: Arc::new(Saver::default()),
        };
        match app.file.clone() {
            Some(path) => ctx.spawn("load", move |_t: &CancelToken| {
                Some(Msg::Loaded(read_outbox(&path)))
            }),
            None => app.set_outbox(Outbox::default()),
        }
        app
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Loaded(o) => {
                if self.outbox.is_none() {
                    self.set_outbox(o.unwrap_or_default());
                    self.schedule(ctx);
                }
            }
            Msg::Draft(text) => self.draft = text,
            Msg::Send => {
                if !self.can_send() {
                    return;
                }
                let text = std::mem::take(&mut self.draft);
                let mut o = self.outbox.take().unwrap_or_default();
                o.send(text, now_ms());
                self.set_outbox(o);
                self.save(ctx);
                self.schedule(ctx);
            }
            Msg::Receipt { id, index } => {
                if let Some(o) = &mut self.outbox
                    && o.receipt(id, index)
                {
                    self.save(ctx);
                }
                self.schedule(ctx);
            }
            Msg::Saved(ok) => self.save_failed = !ok,
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.column("screen", |ui| {
            ui.text("title", "Conversación")
                .style(TextStyle::Headline)
                .heading()
                .test_tag("title")
                .modifier(Modifier::new().padding_xy(16.0, 8.0));
            let messages: &[Message] = self.outbox.as_ref().map_or(&[], |o| o.messages());
            ui.lazy_column("messages", self.keys.clone(), |ui, i| {
                message_row(ui, &messages[i]);
            })
            .modifier(Modifier::new().fill_max_width().weight(1.0))
            .test_tag("messages");
            ui.row("composer", |ui| {
                ui.text_field("draft", self.draft.clone(), Msg::Draft)
                    .placeholder("Mensaje")
                    .keyboard(KeyboardOptions {
                        capitalization: Capitalization::Sentences,
                        auto_correct: true,
                        keyboard_type: KeyboardType::Text,
                        ime_action: ImeAction::Send,
                        single_line: false,
                    })
                    .on_ime_action(Msg::Send)
                    .max_lines(4)
                    .modifier(Modifier::new().weight(1.0))
                    .test_tag("draft");
                ui.button("send", "Enviar", Msg::Send)
                    .enabled(self.can_send())
                    .test_tag("send");
            })
            .modifier(Modifier::new().fill_max_width().padding_xy(16.0, 8.0))
            .vertical(Vertical::CenterVertically)
            .arrangement(Arrangement::SpacedBy(dp(8.0)));
        })
        .modifier(Modifier::new().fill_max_size());
    }

    fn save(&self) -> Option<Vec<u8>> {
        let mut b = SAVE_MAGIC.to_vec();
        b.extend_from_slice(self.draft.as_bytes());
        Some(b)
    }
}

/// Mensaje con su estado, como `MessageRow` de la referencia.
fn message_row(ui: &mut Ui<Msg>, m: &Message) {
    ui.column("row", |ui| {
        ui.text("body", m.text.clone()).style(TextStyle::Body);
        ui.text("state", m.state.label())
            .style(TextStyle::BodySmall)
            .color_role(ColorRole::OnSurfaceVariant)
            .test_tag(format!("state-{}", m.id));
    })
    .modifier(Modifier::new().fill_max_width().padding_xy(16.0, 8.0))
    .test_tag(format!("msg-{}", m.id));
}

unbound_ui_android::export_app!(Chat);
