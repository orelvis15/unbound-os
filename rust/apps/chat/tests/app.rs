//! La app entera sobre el `Runtime`: teclado, envío, recibos y reinicio.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use unbound_app_chat::outbox::{State, receipts};
use unbound_app_chat::{Chat, FILE_NAME, read_outbox};
use unbound_ui::{Env, EventKind, Executor, HostSink, Kind, Runtime};

struct Sink;
impl HostSink for Sink {
    fn apply(&mut self, _b: Vec<u8>) {}
    fn subscribe(&mut self, _id: u64, _s: &str, _a: &[u8]) {}
    fn unsubscribe(&mut self, _id: u64) {}
}

type Job = Box<dyn FnOnce() + Send>;
/// Ejecutor manual: la prueba decide cuándo corren los efectos.
#[derive(Default, Clone)]
struct Manual(Arc<Mutex<Vec<Job>>>);
impl Executor for Manual {
    fn execute(&self, job: Job) {
        self.0.lock().unwrap().push(job);
    }
}

/// Corre los efectos pendientes una vez. Devuelve si había alguno.
fn step(rt: &mut Runtime<Chat>, exec: &Manual) -> bool {
    let jobs = std::mem::take(&mut *exec.0.lock().unwrap());
    let any = !jobs.is_empty();
    for j in jobs {
        j();
    }
    rt.drain();
    any
}

fn settle(rt: &mut Runtime<Chat>, exec: &Manual) {
    while step(rt, exec) {}
}

fn tempdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "unbound-app4-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start(dir: &Path, saved: Option<&[u8]>, exec: &Manual) -> Runtime<Chat> {
    let env = Env {
        files_dir: Some(dir.to_path_buf()),
        ..Env::default()
    };
    Runtime::with_env(
        env,
        saved,
        Box::new(Sink),
        Arc::new(exec.clone()),
        Arc::new(|| {}),
    )
}

fn node(rt: &Runtime<Chat>, tag: &str) -> u64 {
    rt.tree()
        .find_by_tag(tag)
        .unwrap_or_else(|| panic!("falta {tag}"))
        .to_u64()
}

fn type_text(rt: &mut Runtime<Chat>, text: &str) {
    let id = node(rt, "draft");
    rt.event(id, EventKind::TextChanged(text.into()));
}

fn shown(rt: &Runtime<Chat>, tag: &str) -> Option<String> {
    let id = rt.tree().find_by_tag(tag)?;
    Some(rt.tree().props(id)?.text.clone())
}

fn send_enabled(rt: &Runtime<Chat>) -> bool {
    rt.tree().semantics().find("send").unwrap().enabled
}

#[test]
fn the_draft_is_a_text_field_with_the_send_key() {
    let dir = tempdir("field");
    let exec = Manual::default();
    let mut rt = start(&dir, None, &exec);
    settle(&mut rt, &exec);
    let id = rt.tree().find_by_tag("draft").unwrap();
    assert_eq!(rt.tree().kind(id), Some(Kind::TextField));
    let p = rt.tree().props(id).unwrap();
    assert_eq!(p.hint.as_deref(), Some("Mensaje"));
    assert_eq!(p.max_lines, 4);
    assert_eq!(p.keyboard.ime_action, unbound_ui::ImeAction::Send);
    assert!(!p.keyboard.single_line);
    assert!(!send_enabled(&rt));
}

#[test]
fn typing_and_sending_walks_every_receipt() {
    let dir = tempdir("send");
    let exec = Manual::default();
    let mut rt = start(&dir, None, &exec);
    settle(&mut rt, &exec);
    let text = "¿Qué tal? ñ 👩‍👩‍👧 مرحبا";
    type_text(&mut rt, text);
    assert_eq!(shown(&rt, "draft").as_deref(), Some(text));
    assert!(send_enabled(&rt));
    // La tecla de enviar del teclado.
    rt.event(node(&rt, "draft"), EventKind::ImeAction);
    assert_eq!(shown(&rt, "draft").as_deref(), Some(""));
    assert!(!send_enabled(&rt));
    rt.set_lazy_windows([(unbound_ui::Key::from("messages"), 0..1)]);
    assert_eq!(shown(&rt, "state-0").as_deref(), Some("Enviando"));
    settle(&mut rt, &exec);
    assert_eq!(shown(&rt, "state-0").as_deref(), Some("Leído"));
    let saved = read_outbox(&dir.join(FILE_NAME)).unwrap();
    assert_eq!(saved.messages()[0].text, text);
    assert_eq!(saved.messages()[0].state, State::Read);
}

#[test]
fn blank_drafts_are_not_sent() {
    let dir = tempdir("blank");
    let exec = Manual::default();
    let mut rt = start(&dir, None, &exec);
    settle(&mut rt, &exec);
    type_text(&mut rt, " \n ");
    assert!(!send_enabled(&rt));
    rt.event(node(&rt, "draft"), EventKind::ImeAction);
    rt.event(node(&rt, "send"), EventKind::Click);
    settle(&mut rt, &exec);
    assert!(rt.app().outbox().unwrap().messages().is_empty());
    assert_eq!(shown(&rt, "draft").as_deref(), Some(" \n "));
}

#[test]
fn a_restart_keeps_the_draft_and_applies_each_receipt_once() {
    let dir = tempdir("restart");
    let exec = Manual::default();
    let mut rt = start(&dir, None, &exec);
    settle(&mut rt, &exec);
    for t in ["uno", "dos", "tres"] {
        type_text(&mut rt, t);
        rt.event(node(&rt, "send"), EventKind::Click);
    }
    // Primer recibo (el del mensaje 0) y se guarda.
    step(&mut rt, &exec);
    step(&mut rt, &exec);
    type_text(&mut rt, "borrador");
    let saved = rt.save();
    // Muere el proceso con efectos pendientes.
    drop(rt);
    let exec = Manual::default();
    let mut rt = start(&dir, saved.as_deref(), &exec);
    assert_eq!(shown(&rt, "draft").as_deref(), Some("borrador"));
    settle(&mut rt, &exec);
    let o = rt.app().outbox().unwrap();
    assert_eq!(o.messages().len(), 3, "sin duplicados");
    for m in o.messages() {
        assert_eq!(m.state, State::Read, "{}", m.text);
        assert_eq!(usize::from(m.next_receipt), receipts(m.id).len());
    }
    assert_eq!(read_outbox(&dir.join(FILE_NAME)).as_ref(), Some(o));
}
