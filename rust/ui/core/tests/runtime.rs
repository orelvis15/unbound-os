//! Motor de ejecución: reductor, efectos, suscripciones y estado guardado.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use unbound_ui::{
    App, CancelToken, Ctx, EventKind, Executor, HostSink, Patch, PlatformEvent, Prop, Runtime,
    Subscription, Ui, decode,
};

/// Anfitrión de prueba: guarda lotes y altas/bajas de suscripciones.
#[derive(Default)]
struct Log {
    batches: Vec<Vec<Patch>>,
    subs: Vec<String>,
}

struct FakeHost(Rc<RefCell<Log>>);

impl HostSink for FakeHost {
    fn apply(&mut self, batch: Vec<u8>) {
        self.0
            .borrow_mut()
            .batches
            .push(decode(&batch).expect("lote válido").1);
    }
    fn subscribe(&mut self, id: u64, source: &str, args: &[u8]) {
        self.0
            .borrow_mut()
            .subs
            .push(format!("+{id}:{source}:{}", args.len()));
    }
    fn unsubscribe(&mut self, id: u64) {
        self.0.borrow_mut().subs.push(format!("-{id}"));
    }
}

/// Ejecutor manual: los trabajos esperan hasta que la prueba los lanza.
type Job = Box<dyn FnOnce() + Send>;

#[derive(Default, Clone)]
struct Manual(Arc<Mutex<Vec<Job>>>);

impl Executor for Manual {
    fn execute(&self, job: Box<dyn FnOnce() + Send>) {
        self.0.lock().unwrap().push(job);
    }
}

impl Manual {
    fn run_all(&self) {
        let jobs = std::mem::take(&mut *self.0.lock().unwrap());
        for j in jobs {
            j();
        }
    }
    fn pending(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Add,
    Load(u32),
    Loaded(u32),
    Cancel,
    Watch(bool),
    Status(Option<Vec<u8>>),
    Dup,
}

#[derive(Default)]
struct Counter {
    n: u32,
    loaded: Option<u32>,
    watch: bool,
    status: Option<Vec<u8>>,
    dup: bool,
}

impl App for Counter {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        let n = match saved {
            Some([1, a, b, c, d]) => u32::from_le_bytes([*a, *b, *c, *d]),
            _ => 0,
        };
        Counter {
            n,
            ..Counter::default()
        }
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Add => self.n += 1,
            Msg::Load(v) => ctx.spawn("load", move |_t: &CancelToken| Some(Msg::Loaded(v))),
            Msg::Loaded(v) => self.loaded = Some(v),
            Msg::Cancel => ctx.cancel("load"),
            Msg::Watch(on) => self.watch = on,
            Msg::Status(s) => self.status = s,
            Msg::Dup => self.dup = true,
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.column("main", |ui| {
            ui.text("count", format!("Contador · {}", self.n))
                .test_tag("count");
            ui.button("add", "Sumar", Msg::Add).test_tag("add");
            if let Some(v) = self.loaded {
                ui.text("loaded", format!("cargado {v}"));
            }
            let status = match &self.status {
                Some(s) => format!("estado {}", s.len()),
                None => "Sin verificar".to_string(),
            };
            ui.text("status", status).test_tag("status");
            if self.dup {
                ui.text("status", "otra");
            }
        });
    }

    fn save(&self) -> Option<Vec<u8>> {
        let mut v = vec![1];
        v.extend_from_slice(&self.n.to_le_bytes());
        Some(v)
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        if !self.watch {
            return vec![];
        }
        vec![Subscription::platform(
            "tunnel",
            "unbound.tunnel.status",
            vec![],
            |ev| {
                Some(match ev {
                    PlatformEvent::Data(d) => Msg::Status(Some(d)),
                    PlatformEvent::Lost => Msg::Status(None),
                })
            },
        )]
    }
}

type Harness = (Runtime<Counter>, Rc<RefCell<Log>>, Manual, Arc<Mutex<u32>>);

fn runtime(saved: Option<&[u8]>) -> Harness {
    let log = Rc::new(RefCell::new(Log::default()));
    let exec = Manual::default();
    let wakes = Arc::new(Mutex::new(0u32));
    let w = wakes.clone();
    let rt = Runtime::<Counter>::new(
        saved,
        Box::new(FakeHost(log.clone())),
        Arc::new(exec.clone()),
        Arc::new(move || *w.lock().unwrap() += 1),
    );
    (rt, log, exec, wakes)
}

fn tap(rt: &mut Runtime<Counter>, tag: &str) {
    let id = rt.tree().find_by_tag(tag).unwrap();
    rt.event(id.to_u64(), EventKind::Click);
}

#[test]
fn tap_updates_only_the_label_and_idle_frames_emit_nothing() {
    let (mut rt, log, _, _) = runtime(None);
    assert_eq!(log.borrow().batches.len(), 1, "primera composición");
    tap(&mut rt, "add");
    let count = rt.tree().find_by_tag("count").unwrap();
    assert_eq!(
        log.borrow().batches[1],
        vec![
            Patch::Update {
                id: count,
                props: vec![Prop::Text("Contador · 1".into())]
            },
            Patch::Layout
        ]
    );
    // Evento sobre un nodo inexistente: se descarta sin componer de más.
    let before = rt.stats().clone();
    rt.event(0xdead_0000_0001, EventKind::Click);
    assert_eq!(rt.stats().dropped_events, before.dropped_events + 1);
    assert_eq!(log.borrow().batches.len(), 2);
}

#[test]
fn replaced_effect_result_is_discarded() {
    let (mut rt, log, exec, wakes) = runtime(None);
    rt.send(Msg::Load(1));
    rt.send(Msg::Load(2));
    assert_eq!(exec.pending(), 2);
    exec.run_all();
    assert_eq!(*wakes.lock().unwrap(), 1, "solo el vigente despierta");
    rt.drain();
    assert_eq!(rt.app().loaded, Some(2));
    let last = log.borrow().batches.last().cloned().unwrap();
    assert!(last.iter().any(|p| matches!(p, Patch::Create { props, .. } if props.contains(&Prop::Text("cargado 2".into())))));
}

#[test]
fn cancelled_effect_never_delivers() {
    let (mut rt, _, exec, wakes) = runtime(None);
    rt.send(Msg::Load(7));
    rt.send(Msg::Cancel);
    exec.run_all();
    rt.drain();
    assert_eq!(rt.app().loaded, None);
    assert_eq!(*wakes.lock().unwrap(), 0);
}

#[test]
fn effect_finishing_after_a_newer_one_started_is_stale() {
    let (mut rt, _, exec, _) = runtime(None);
    rt.send(Msg::Load(1));
    // El primero termina y deja su resultado antes de que se recoja…
    exec.run_all();
    // …pero entretanto se lanzó otro con la misma clave.
    rt.send(Msg::Load(2));
    rt.drain();
    assert_eq!(rt.app().loaded, None, "el resultado viejo no se aplica");
    assert_eq!(
        rt.stats().stale_results,
        1,
        "ya estaba en el buzón: se descarta al recogerlo"
    );
    exec.run_all();
    rt.drain();
    assert_eq!(rt.app().loaded, Some(2));
}

#[test]
fn subscriptions_follow_state_exactly_once() {
    let (mut rt, log, _, _) = runtime(None);
    rt.send(Msg::Watch(true));
    rt.send(Msg::Add); // sigue vigente: ni baja ni alta
    assert_eq!(log.borrow().subs, vec!["+1:unbound.tunnel.status:0"]);
    rt.platform_event(1, PlatformEvent::Data(vec![1, 2, 3]));
    assert_eq!(rt.app().status, Some(vec![1, 2, 3]));
    rt.platform_event(1, PlatformEvent::Lost);
    assert_eq!(rt.app().status, None, "servicio perdido: sin verificar");
    let status = rt.tree().find_by_tag("status").unwrap();
    assert_eq!(rt.tree().props(status).unwrap().text, "Sin verificar");
    rt.send(Msg::Watch(false));
    assert_eq!(log.borrow().subs, vec!["+1:unbound.tunnel.status:0", "-1"]);
    rt.platform_event(1, PlatformEvent::Data(vec![9]));
    assert_eq!(rt.app().status, None);
    assert_eq!(rt.stats().stale_platform_events, 1);
    rt.send(Msg::Watch(true));
    assert_eq!(
        log.borrow().subs.last().unwrap(),
        "+2:unbound.tunnel.status:0",
        "alta nueva con otro id"
    );
}

#[test]
fn saved_state_survives_recreation() {
    let (mut rt, _, _, _) = runtime(None);
    tap(&mut rt, "add");
    tap(&mut rt, "add");
    let saved = rt.save().unwrap();
    drop(rt);
    let (rt2, log2, _, _) = runtime(Some(&saved));
    assert_eq!(rt2.app().n, 2);
    let first = &log2.borrow().batches[0];
    assert!(first.iter().any(|p| matches!(p, Patch::Create { props, .. } if props.contains(&Prop::Text("Contador · 2".into())))));
}

#[test]
fn destroy_cancels_effects_and_unsubscribes() {
    let (mut rt, log, exec, wakes) = runtime(None);
    rt.send(Msg::Watch(true));
    rt.send(Msg::Load(3));
    rt.destroy();
    exec.run_all();
    rt.drain();
    assert_eq!(*wakes.lock().unwrap(), 0);
    assert_eq!(log.borrow().subs, vec!["+1:unbound.tunnel.status:0", "-1"]);
    rt.destroy();
    assert_eq!(log.borrow().subs.len(), 2, "baja exactamente una vez");
}

#[test]
fn a_thousand_updates_keep_the_last_state() {
    let (mut rt, log, _, _) = runtime(None);
    let add = rt.tree().find_by_tag("add").unwrap().to_u64();
    for _ in 0..1000 {
        rt.event(add, EventKind::Click);
    }
    assert_eq!(rt.app().n, 1000);
    let count = rt.tree().find_by_tag("count").unwrap();
    assert_eq!(rt.tree().props(count).unwrap().text, "Contador · 1000");
    assert_eq!(log.borrow().batches.len(), 1001);
}

#[test]
fn invalid_composition_keeps_the_previous_screen() {
    let (mut rt, log, _, _) = runtime(None);
    rt.send(Msg::Dup);
    assert_eq!(rt.stats().compose_errors, 1);
    assert!(rt.last_error().is_some());
    assert_eq!(log.borrow().batches.len(), 1);
    tap(&mut rt, "add");
    assert_eq!(rt.app().n, 1, "la pantalla anterior sigue operativa");
}

#[test]
fn thread_pool_runs_effects_off_the_ui_thread() {
    use std::sync::mpsc;
    use unbound_ui::ThreadPool;
    let log = Rc::new(RefCell::new(Log::default()));
    let (tx, rx) = mpsc::channel::<()>();
    let tx = Mutex::new(tx);
    let mut rt = Runtime::<Counter>::new(
        None,
        Box::new(FakeHost(log)),
        Arc::new(ThreadPool::new(2)),
        Arc::new(move || {
            let _ = tx.lock().unwrap().send(());
        }),
    );
    rt.send(Msg::Load(5));
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .expect("el trabajador despierta");
    rt.drain();
    assert_eq!(rt.app().loaded, Some(5));
}
