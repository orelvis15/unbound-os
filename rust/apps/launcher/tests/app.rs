//! El lanzador entero sobre el `Runtime`: lista, búsqueda, favoritas,
//! «atrás», Inicio y apps que ya no están.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use unbound_app_launcher::{LIST, Launcher, action, apps, favorites, strings};
use unbound_ui::platform::{self, NEW_INTENT};
use unbound_ui::{CallResult, Env, EventKind, Executor, HostSink, Key, PlatformEvent, Runtime};

#[derive(Default)]
struct Host {
    subs: Vec<(u64, String)>,
    calls: Vec<(u64, String, Vec<u8>)>,
    back: Vec<bool>,
}

#[derive(Clone, Default)]
struct Sink(Rc<RefCell<Host>>);
impl HostSink for Sink {
    fn apply(&mut self, _b: Vec<u8>) {}
    fn subscribe(&mut self, id: u64, s: &str, _a: &[u8]) {
        self.0.borrow_mut().subs.push((id, s.to_string()));
    }
    fn unsubscribe(&mut self, id: u64) {
        self.0.borrow_mut().subs.retain(|(i, _)| *i != id);
    }
    fn call(&mut self, id: u64, target: &str, args: &[u8]) {
        self.0
            .borrow_mut()
            .calls
            .push((id, target.to_string(), args.to_vec()));
    }
    fn back_handler(&mut self, enabled: bool) {
        self.0.borrow_mut().back.push(enabled);
    }
}

type Job = Box<dyn FnOnce() + Send>;
#[derive(Default, Clone)]
struct Manual(Arc<Mutex<Vec<Job>>>);
impl Executor for Manual {
    fn execute(&self, job: Job) {
        self.0.lock().unwrap().push(job);
    }
}

struct T {
    rt: Runtime<Launcher>,
    host: Sink,
    exec: Manual,
}

fn tempdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "unbound-app5-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Instantánea con el formato de `Apps.java`.
fn snapshot(profiles: &[(u64, u8)], list: &[(&str, &str, &str, u64)]) -> Vec<u8> {
    let mut v = vec![1];
    v.extend_from_slice(&(profiles.len() as u32).to_le_bytes());
    for (s, bits) in profiles {
        v.extend_from_slice(&s.to_le_bytes());
        v.push(*bits);
    }
    v.extend_from_slice(&(list.len() as u32).to_le_bytes());
    for (label, pkg, cls, serial) in list {
        for s in [label, pkg, cls] {
            v.extend_from_slice(&(s.len() as u32).to_le_bytes());
            v.extend_from_slice(s.as_bytes());
        }
        v.extend_from_slice(&serial.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
    }
    v
}

/// Perfil propio (0) y de trabajo (10), los dos desbloqueados.
const PROFILES: &[(u64, u8)] = &[(0, 0b011), (10, 0b011)];

const APPS: &[(&str, &str, &str, u64)] = &[
    ("Reloj", "com.android.deskclock", ".DeskClock", 0),
    ("Cámara", "com.android.camera2", ".Camera", 0),
    ("Calculadora", "com.android.calculator2", ".Calculator", 0),
    ("Calendario", "com.android.calendar", ".AllInOne", 0),
    ("Contactos", "com.android.contacts", ".People", 0),
    ("Correo", "com.android.email", ".Welcome", 0),
    ("Chrome", "com.android.chrome", ".Main", 0),
    ("Chat de trabajo", "com.work.chat", ".Main", 10),
];

impl T {
    fn start(dir: &Path, saved: Option<&[u8]>) -> T {
        let host = Sink::default();
        let exec = Manual::default();
        let env = Env {
            files_dir: Some(dir.to_path_buf()),
            locale: "es-ES".into(),
            ..Env::default()
        };
        let rt = Runtime::with_env(
            env,
            saved,
            Box::new(host.clone()),
            Arc::new(exec.clone()),
            Arc::new(|| {}),
        );
        let mut t = T { rt, host, exec };
        t.settle();
        t.rt.set_lazy_windows([(Key::from(LIST), 0..64)]);
        t
    }

    fn settle(&mut self) {
        loop {
            let jobs = std::mem::take(&mut *self.exec.0.lock().unwrap());
            if jobs.is_empty() {
                break;
            }
            for j in jobs {
                j();
            }
            self.rt.drain();
        }
    }

    fn sub(&self, source: &str) -> u64 {
        self.host
            .0
            .borrow()
            .subs
            .iter()
            .find(|(_, s)| s == source)
            .unwrap_or_else(|| panic!("sin suscripción a {source}"))
            .0
    }

    fn deliver(&mut self, profiles: &[(u64, u8)], list: &[(&str, &str, &str, u64)]) {
        let id = self.sub(apps::SOURCE);
        self.rt
            .platform_event(id, PlatformEvent::Data(snapshot(profiles, list)));
        self.settle();
    }

    fn tags(&self) -> Vec<String> {
        self.rt
            .tree()
            .semantics()
            .walk()
            .into_iter()
            .filter_map(|n| n.test_tag.clone())
            .filter(|t| t != "search" && t != "apps")
            .collect()
    }

    fn labels(&self, prefix: &str) -> Vec<String> {
        let sem = self.rt.tree().semantics();
        sem.walk()
            .into_iter()
            .filter(|n| n.test_tag.as_deref().is_some_and(|t| t.starts_with(prefix)))
            .map(merged)
            .collect()
    }

    fn node(&self, tag: &str) -> u64 {
        self.rt
            .tree()
            .find_by_tag(tag)
            .unwrap_or_else(|| panic!("falta {tag}: {:?}", self.tags()))
            .to_u64()
    }

    fn type_text(&mut self, q: &str) {
        let id = self.node("search");
        self.rt.event(id, EventKind::TextChanged(q.into()));
        self.settle();
    }

    fn calls(&self, target: &str) -> Vec<(u64, Vec<u8>)> {
        self.host
            .0
            .borrow()
            .calls
            .iter()
            .filter(|(_, t, _)| t == target)
            .map(|(i, _, a)| (*i, a.clone()))
            .collect()
    }
}

/// Lo que lee TalkBack de un nodo que agrupa a sus hijos.
fn merged(n: &unbound_ui::SemanticsNode) -> String {
    let mut parts = vec![n.label.clone()];
    parts.extend(n.children.iter().map(merged));
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}

fn ready(tag: &str) -> (PathBuf, T) {
    let dir = tempdir(tag);
    let mut t = T::start(&dir, None);
    t.deliver(PROFILES, APPS);
    (dir, t)
}

fn target(pkg: &str, cls: &str, serial: u64) -> Vec<u8> {
    let mut v = Vec::new();
    for s in [pkg, cls] {
        v.extend_from_slice(&(s.len() as u32).to_le_bytes());
        v.extend_from_slice(s.as_bytes());
    }
    v.extend_from_slice(&serial.to_le_bytes());
    v
}

#[test]
fn nothing_is_listed_until_apps_and_favorites_arrive() {
    let dir = tempdir("wait");
    let mut t = T::start(&dir, None);
    assert!(t.tags().is_empty());
    assert!(t.rt.tree().find_by_tag("search").is_some());
    t.deliver(PROFILES, APPS);
    assert_eq!(t.tags().first().map(String::as_str), Some("all-header"));
    assert_eq!(t.tags().last().map(String::as_str), Some("choose-launcher"));
}

#[test]
fn the_search_field_is_the_launcher3_one() {
    let (_d, t) = ready("field");
    let id = t.rt.tree().find_by_tag("search").unwrap();
    let p = t.rt.tree().props(id).unwrap();
    assert_eq!(p.hint.as_deref(), Some(strings::SEARCH_HINT));
    assert_eq!(p.keyboard.ime_action, unbound_ui::ImeAction::Search);
    assert_eq!(p.keyboard.capitalization, unbound_ui::Capitalization::Words);
    assert!(!p.keyboard.auto_correct);
    assert!(p.keyboard.single_line);
}

#[test]
fn search_keeps_at_most_five_and_only_searchable_apps() {
    let (_d, mut t) = ready("search");
    t.type_text("c");
    let found = t.labels("app-");
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(
        found.iter().all(|l| l.to_lowercase().starts_with('c')),
        "{found:?}"
    );
    assert!(t.rt.tree().find_by_tag("all-header").is_none());
    assert!(t.rt.tree().find_by_tag("choose-launcher").is_none());
    // El perfil de trabajo en pausa no entra en la búsqueda.
    t.deliver(&[(0, 0b011), (10, 0b110)], APPS);
    t.type_text("chat");
    assert_eq!(t.labels("no-results"), vec![strings::no_results("chat")]);
    assert_eq!(t.rt.app().results(), Vec::<usize>::new());
}

#[test]
fn a_paused_profile_shows_its_apps_disabled_and_does_not_open_them() {
    let (_d, mut t) = ready("quiet");
    t.deliver(&[(0, 0b011), (10, 0b110)], APPS);
    let tag = "app-com.work.chat/.Main#10";
    let sem = t.rt.tree().semantics();
    assert!(!sem.find(tag).unwrap().enabled);
    let id = t.node(tag);
    t.rt.event(id, EventKind::Click);
    t.settle();
    assert!(t.calls(action::START).is_empty());
}

#[test]
fn the_search_key_opens_the_first_result_and_a_missing_app_says_so() {
    let (_d, mut t) = ready("submit");
    t.type_text("cal");
    let first = t.rt.app().results()[0];
    let app = t.rt.app().apps()[first].clone();
    let id = t.node("search");
    t.rt.event(id, EventKind::ImeAction);
    t.settle();
    let calls = t.calls(action::START);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, target(&app.package, &app.class, app.serial));
    t.rt.call_result(calls[0].0, CallResult::Ok(vec![0]));
    t.settle();
    assert!(t.calls(platform::TOAST).is_empty());
    // Sin resultados, Buscar no abre nada.
    t.type_text("zzz");
    let id = t.node("search");
    t.rt.event(id, EventKind::ImeAction);
    t.settle();
    assert_eq!(t.calls(action::START).len(), 1);
    // Tocar una app que ya no está: el aviso de Launcher3.
    t.type_text("");
    let id = t.node("app-com.android.deskclock/.DeskClock#0");
    t.rt.event(id, EventKind::Click);
    t.settle();
    let (call, _) = t.calls(action::START)[1].clone();
    t.rt.call_result(call, CallResult::Ok(vec![1]));
    t.settle();
    let toasts = t.calls(platform::TOAST);
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].1, platform::toast(strings::NOT_INSTALLED, false));
}

#[test]
fn long_click_pins_a_favorite_that_survives_a_restart() {
    let (dir, mut t) = ready("favs");
    let tag = "app-com.android.email/.Welcome#0";
    let sem = t.rt.tree().semantics();
    let n = sem.find(tag).unwrap();
    assert!(n.long_clickable);
    assert_eq!(n.long_click_label.as_deref(), Some(strings::ADD_FAVORITE));
    let id = t.node(tag);
    t.rt.event(id, EventKind::LongClick);
    t.settle();
    let tags = t.tags();
    assert_eq!(
        &tags[..3],
        [
            "favorites-header",
            "fav-com.android.email/.Welcome#0",
            "all-header"
        ]
    );
    let sem = t.rt.tree().semantics();
    assert_eq!(
        sem.find(tag).unwrap().long_click_label.as_deref(),
        Some(strings::REMOVE_FAVORITE)
    );
    assert_eq!(
        favorites::read(&dir.join(favorites::FILE_NAME)).len(),
        1,
        "guardada en el archivo"
    );
    // Otra instancia (proceso nuevo) las lee del archivo.
    let mut again = T::start(&dir, None);
    again.deliver(PROFILES, APPS);
    assert_eq!(again.tags()[1], "fav-com.android.email/.Welcome#0");
    // Quitarla desde su fila de favoritas.
    let id = again.node("fav-com.android.email/.Welcome#0");
    again.rt.event(id, EventKind::LongClick);
    again.settle();
    assert_eq!(again.tags()[0], "all-header");
    assert!(favorites::read(&dir.join(favorites::FILE_NAME)).is_empty());
}

#[test]
fn a_favorite_whose_app_is_gone_is_hidden_until_it_returns() {
    let (_d, mut t) = ready("gone");
    let id = t.node("app-com.android.chrome/.Main#0");
    t.rt.event(id, EventKind::LongClick);
    t.settle();
    let without: Vec<_> = APPS
        .iter()
        .copied()
        .filter(|a| a.1 != "com.android.chrome")
        .collect();
    t.deliver(PROFILES, &without);
    assert_eq!(t.tags()[0], "all-header");
    t.deliver(PROFILES, APPS);
    assert_eq!(t.tags()[1], "fav-com.android.chrome/.Main#0");
}

#[test]
fn back_clears_the_search_only_while_there_is_one() {
    let (_d, mut t) = ready("back");
    assert_eq!(t.host.0.borrow().back.last(), None);
    t.type_text("ca");
    assert_eq!(t.host.0.borrow().back.last(), Some(&true));
    t.rt.back();
    t.settle();
    assert_eq!(t.rt.app().query(), "");
    assert_eq!(t.host.0.borrow().back.last(), Some(&false));
    assert_eq!(t.rt.take_scroll_requests().len(), 1);
    assert_eq!(t.calls(platform::CLEAR_FOCUS).len(), 1);
}

#[test]
fn home_resets_search_focus_and_scroll() {
    let (_d, mut t) = ready("home");
    t.type_text("re");
    let id = t.sub(NEW_INTENT);
    // Un intent sin HOME (otra app pidió MAIN): no cambia nada.
    t.rt.platform_event(id, PlatformEvent::Data(vec![1, 0b011]));
    t.settle();
    assert_eq!(t.rt.app().query(), "re");
    t.rt.platform_event(id, PlatformEvent::Data(vec![1, 0b110]));
    t.settle();
    assert_eq!(t.rt.app().query(), "");
    let scrolls = t.rt.take_scroll_requests();
    assert_eq!(scrolls.len(), 1);
    assert_eq!((scrolls[0].index, scrolls[0].offset), (0, 0));
    assert_eq!(t.calls(platform::CLEAR_FOCUS).len(), 1);
}

#[test]
fn the_query_survives_recreation_and_nothing_else_is_saved() {
    let (dir, mut t) = ready("save");
    t.type_text("Café ñ");
    let saved = t.rt.save().unwrap();
    assert_eq!(saved[0], 1);
    let mut again = T::start(&dir, Some(&saved));
    again.deliver(PROFILES, APPS);
    assert_eq!(again.rt.app().query(), "Café ñ");
    let bad = T::start(&dir, Some(&[9, b'x']));
    assert_eq!(bad.rt.app().query(), "");
}

#[test]
fn row_keys_are_unique_and_stable() {
    let (_d, mut t) = ready("keys");
    let id = t.node("app-com.android.email/.Welcome#0");
    t.rt.event(id, EventKind::LongClick);
    t.settle();
    let keys = |t: &T| -> Vec<Key> {
        let list = t.rt.tree().find_by_tag("apps").unwrap();
        t.rt.tree()
            .children(list)
            .iter()
            .filter_map(|c| t.rt.tree().key(*c).cloned())
            .collect()
    };
    let a = keys(&t);
    let unique: std::collections::HashSet<_> = a.iter().cloned().collect();
    assert_eq!(unique.len(), a.len(), "claves repetidas");
    // La misma lista recibida otra vez da las mismas claves.
    t.deliver(PROFILES, APPS);
    assert_eq!(keys(&t), a);
}

#[test]
fn a_broken_snapshot_keeps_what_is_shown() {
    let (_d, mut t) = ready("broken");
    let before = t.tags();
    let id = t.sub(apps::SOURCE);
    t.rt.platform_event(id, PlatformEvent::Data(vec![1, 0xff]));
    t.rt.platform_event(id, PlatformEvent::Lost);
    t.settle();
    assert_eq!(t.tags(), before);
}
