//! R-02 (Parte II §26): mil actualizaciones seguidas.
//!
//! Memoria acotada (la arena no crece más allá del máximo de nodos vivos a la
//! vez) y último estado correcto (el árbol publicado es exactamente el que
//! resulta de componer el modelo final desde cero). Con `--release
//! --nocapture` imprime el coste por actualización.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use unbound_ui::{
    App, Ctx, Executor, HostSink, NodeId, PlatformEvent, Runtime, SemanticsNode, Subscription,
    Tree, Ui, decode,
};

#[derive(Default)]
struct Sink {
    batches: usize,
    bytes: usize,
    max_batch: usize,
    sub: Option<u64>,
}

struct Host(Rc<RefCell<Sink>>);

impl HostSink for Host {
    fn apply(&mut self, batch: Vec<u8>) {
        decode(&batch).expect("lote válido");
        let mut s = self.0.borrow_mut();
        s.batches += 1;
        s.bytes += batch.len();
        s.max_batch = s.max_batch.max(batch.len());
    }
    fn subscribe(&mut self, id: u64, _source: &str, _args: &[u8]) {
        self.0.borrow_mut().sub = Some(id);
    }
    fn unsubscribe(&mut self, _id: u64) {}
}

struct NoExec;
impl Executor for NoExec {
    fn execute(&self, _job: Box<dyn FnOnce() + Send>) {}
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Tick(u32),
    Feed(PlatformEvent),
}

/// Lista con claves que cambia de orden, de textos y de tamaño en cada tic.
#[derive(Default)]
struct Feed {
    tick: u32,
    rows: Vec<u32>,
    last_feed: usize,
}

fn rows_for(tick: u32) -> Vec<u32> {
    // Entre 50 y 149 filas; claves de una ventana móvil y rotada.
    let n = 50 + (tick.wrapping_mul(2_654_435_761) % 100);
    let start = tick % 37;
    let mut v: Vec<u32> = (start..start + n).collect();
    let k = v.len();
    v.rotate_left((tick as usize * 7) % k);
    v
}

impl App for Feed {
    type Msg = Msg;

    fn init(_saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        Feed {
            rows: rows_for(0),
            ..Feed::default()
        }
    }

    fn update(&mut self, msg: Msg, _ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Tick(t) => {
                self.tick = t;
                self.rows = rows_for(t);
            }
            Msg::Feed(PlatformEvent::Data(d)) => self.last_feed = d.len(),
            Msg::Feed(PlatformEvent::Lost) => self.last_feed = 0,
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.vertical_scroll("list", |ui| {
            ui.text(
                "head",
                format!("tic {} · feed {}", self.tick, self.last_feed),
            )
            .test_tag("head");
            for &r in &self.rows {
                ui.row(u64::from(r), |ui| {
                    ui.text("label", format!("fila {r} @ {}", self.tick % 10));
                    if (r + self.tick).is_multiple_of(3) {
                        ui.text("badge", "•");
                    }
                });
            }
        });
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        vec![Subscription::platform(
            "feed",
            "test.feed",
            Vec::new(),
            |ev| Some(Msg::Feed(ev)),
        )]
    }
}

/// Lo que percibe una persona, sin los identificadores internos (que, como
/// es debido, no coinciden entre un árbol reconciliado y uno nuevo).
#[derive(Debug, PartialEq)]
struct Seen {
    role: String,
    label: String,
    flags: (bool, Option<bool>, bool, bool, bool),
    tag: Option<String>,
    children: Vec<Seen>,
}

fn seen(n: &SemanticsNode) -> Seen {
    Seen {
        role: format!("{:?}", n.role),
        label: n.label.clone(),
        flags: (n.enabled, n.checked, n.heading, n.live_region, n.clickable),
        tag: n.test_tag.clone(),
        children: n.children.iter().map(seen).collect(),
    }
}

/// Todo lo publicado por nodo (tipo, propiedades, modificadores y hijos en
/// orden), sin identificadores, más la semántica.
fn shape(t: &Tree<Msg>, id: NodeId, out: &mut String) {
    use std::fmt::Write;
    let _ = write!(
        out,
        "({:?} {:?} {:?} [",
        t.kind(id),
        t.props(id),
        t.layout_data(id)
    );
    for &c in t.children(id) {
        shape(t, c, out);
    }
    out.push_str("])");
}

fn snapshot(t: &Tree<Msg>) -> (Seen, String) {
    let mut s = String::new();
    shape(t, NodeId::ROOT, &mut s);
    (seen(&t.semantics()), s)
}

fn published(rt: &Runtime<Feed>) -> (Seen, String) {
    snapshot(rt.tree())
}

fn fresh(model: &Feed) -> (Seen, String) {
    let mut t: Tree<Msg> = Tree::new();
    t.compose(|ui| model.view(ui)).expect("composición válida");
    snapshot(&t)
}

fn max_nodes() -> usize {
    // 1 raíz + lista + cabecera + 149 filas × (fila + etiqueta + insignia).
    3 + 149 * 3
}

#[test]
fn a_thousand_updates_keep_memory_bounded_and_end_in_the_right_state() {
    let sink = Rc::new(RefCell::new(Sink::default()));
    let mut rt = Runtime::<Feed>::new(
        None,
        Box::new(Host(sink.clone())),
        Arc::new(NoExec),
        Arc::new(|| {}),
    );
    let t0 = Instant::now();
    for t in 1..=1000 {
        rt.send(Msg::Tick(t));
    }
    let elapsed = t0.elapsed();
    assert_eq!(rt.stats().compose_errors, 0);
    assert_eq!(published(&rt), fresh(rt.app()), "último estado correcto");
    assert!(
        rt.tree().slot_count() <= max_nodes() + 1,
        "arena acotada: {} huecos para un máximo de {} nodos vivos",
        rt.tree().slot_count(),
        max_nodes()
    );
    let s = sink.borrow();
    assert_eq!(s.batches, 1001, "un lote por actualización con cambios");
    eprintln!(
        "R-02: 1000 actualizaciones en {:?} ({:?} por actualización), {} B por lote de media, máx. {} B",
        elapsed,
        elapsed / 1000,
        s.bytes / s.batches,
        s.max_batch
    );
}

#[test]
fn a_thousand_platform_events_keep_only_the_last_one() {
    let sink = Rc::new(RefCell::new(Sink::default()));
    let mut rt = Runtime::<Feed>::new(
        None,
        Box::new(Host(sink.clone())),
        Arc::new(NoExec),
        Arc::new(|| {}),
    );
    let sub = sink.borrow().sub.expect("suscrito al arrancar");
    for i in 0..1000usize {
        let ev = if i % 250 == 249 {
            PlatformEvent::Lost
        } else {
            PlatformEvent::Data(vec![0; i % 64])
        };
        rt.platform_event(sub, ev);
    }
    rt.platform_event(sub, PlatformEvent::Data(vec![0; 42]));
    let head = rt.tree().find_by_tag("head").unwrap();
    assert_eq!(rt.tree().props(head).unwrap().text, "tic 0 · feed 42");
    assert_eq!(published(&rt), fresh(rt.app()));
    assert!(rt.tree().slot_count() <= max_nodes() + 1);
}
