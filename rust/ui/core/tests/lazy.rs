//! Listas perezosas: solo se compone la ventana que pide la medida, cada
//! elemento conserva su nodo por clave y la ventana se puede mover.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use unbound_ui::{
    App, ColorRole, Ctx, Executor, HostSink, Key, Kind, Patch, Role, Runtime, Ui, decode,
};

struct Log(Rc<RefCell<Vec<Vec<Patch>>>>);

impl HostSink for Log {
    fn apply(&mut self, batch: Vec<u8>) {
        self.0
            .borrow_mut()
            .push(decode(&batch).expect("lote válido").1);
    }
    fn subscribe(&mut self, _id: u64, _source: &str, _args: &[u8]) {}
    fn unsubscribe(&mut self, _id: u64) {}
}

struct Inline;
impl Executor for Inline {
    fn execute(&self, job: Box<dyn FnOnce() + Send>) {
        job();
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    /// Inserta un elemento nuevo arriba.
    Prepend,
    /// Elementos con dos raíces.
    Twin,
    /// Clave repetida.
    Dup,
}

struct List {
    keys: Rc<[u64]>,
    next: u64,
    twin: bool,
}

impl App for List {
    type Msg = Msg;
    fn init(_saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        List {
            keys: (100..200).collect::<Vec<u64>>().into(),
            next: 1000,
            twin: false,
        }
    }
    fn update(&mut self, msg: Msg, _ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Prepend => {
                let mut k = vec![self.next];
                self.next += 1;
                k.extend_from_slice(&self.keys);
                self.keys = k.into();
            }
            Msg::Twin => self.twin = true,
            Msg::Dup => {
                let mut k = self.keys.to_vec();
                k[1] = k[0];
                self.keys = k.into();
            }
        }
    }
    fn view(&self, ui: &mut Ui<Msg>) {
        let twin = self.twin;
        let keys = self.keys.clone();
        ui.lazy_column("list", self.keys.clone(), |ui, i| {
            if twin {
                ui.text("a", format!("a{}", keys[i]));
                ui.text("b", format!("b{}", keys[i]));
            } else {
                ui.text("t", format!("item {}", keys[i]))
                    .color_role(ColorRole::OnSurfaceVariant);
            }
        })
        .content_padding(0.0, 8.0, 0.0, 8.0);
    }
}

/// Lotes de parches que recibe el anfitrión, en orden.
type Batches = Rc<RefCell<Vec<Vec<Patch>>>>;

fn rt() -> (Runtime<List>, Batches) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let rt = Runtime::<List>::new(
        None,
        Box::new(Log(log.clone())),
        Arc::new(Inline),
        Arc::new(|| {}),
    );
    (rt, log)
}

fn list(rt: &Runtime<List>) -> unbound_ui::NodeId {
    let root = unbound_ui::NodeId::ROOT;
    let id = rt.tree().children(root)[0];
    assert_eq!(rt.tree().kind(id), Some(Kind::LazyColumn));
    id
}

fn item_keys(rt: &Runtime<List>) -> Vec<Key> {
    let l = list(rt);
    rt.tree()
        .children(l)
        .iter()
        .map(|c| rt.tree().key(*c).unwrap().clone())
        .collect()
}

fn counts(batch: &[Patch]) -> (usize, usize) {
    let created = batch
        .iter()
        .filter(|p| matches!(p, Patch::Create { .. }))
        .count();
    let removed = batch
        .iter()
        .filter(|p| matches!(p, Patch::Remove { .. }))
        .count();
    (created, removed)
}

#[test]
fn composes_nothing_until_the_measure_asks() {
    let (rt, _) = rt();
    assert!(item_keys(&rt).is_empty());
    let (_, params) = rt.tree().layout_data(list(&rt)).unwrap();
    let lazy = params.lazy.as_ref().expect("datos de la lista");
    assert_eq!(lazy.keys.len(), 100);
    assert_eq!(lazy.first, 0);
    assert_eq!(lazy.content_padding[1].0, 8.0);
}

#[test]
fn composes_only_the_window_with_item_keys() {
    let (mut rt, log) = rt();
    assert!(rt.set_lazy_windows([(Key::from("list"), 10..15)]));
    assert_eq!(item_keys(&rt), (110..115).map(Key::Int).collect::<Vec<_>>());
    let (_, params) = rt.tree().layout_data(list(&rt)).unwrap();
    assert_eq!(params.lazy.as_ref().unwrap().first, 10);
    // La misma ventana no recompone.
    let n = log.borrow().len();
    assert!(!rt.set_lazy_windows([(Key::from("list"), 10..15)]));
    assert_eq!(log.borrow().len(), n);
}

#[test]
fn moving_the_window_keeps_the_nodes_that_stay() {
    let (mut rt, log) = rt();
    rt.set_lazy_windows([(Key::from("list"), 10..15)]);
    let kept = rt.tree().children(list(&rt))[3];
    rt.set_lazy_windows([(Key::from("list"), 12..18)]);
    let batch = log.borrow().last().unwrap().clone();
    // Salen 110 y 111, entran 115, 116 y 117: tres altas y dos bajas.
    assert_eq!(counts(&batch), (3, 2));
    assert_eq!(rt.tree().children(list(&rt))[1], kept);
}

#[test]
fn inserting_above_keeps_each_item_on_its_node() {
    let (mut rt, log) = rt();
    rt.set_lazy_windows([(Key::from("list"), 0..5)]);
    let first = rt.tree().children(list(&rt))[0];
    rt.send(Msg::Prepend);
    // La ventana sigue en 0..5: entra el nuevo, sale el último, y el que era
    // primero conserva su nodo en la segunda posición.
    let batch = log.borrow().last().unwrap().clone();
    assert_eq!(counts(&batch), (1, 1));
    assert_eq!(rt.tree().children(list(&rt))[1], first);
    assert_eq!(item_keys(&rt)[0], Key::Int(1000));
}

#[test]
fn several_roots_are_wrapped_in_a_box() {
    let (mut rt, _) = rt();
    rt.send(Msg::Twin);
    rt.set_lazy_windows([(Key::from("list"), 0..2)]);
    let item = rt.tree().children(list(&rt))[0];
    assert_eq!(rt.tree().kind(item), Some(Kind::Box));
    assert_eq!(rt.tree().key(item), Some(&Key::Int(100)));
    assert_eq!(rt.tree().children(item).len(), 2);
}

#[test]
fn repeated_item_keys_are_rejected() {
    let (mut rt, _) = rt();
    rt.set_lazy_windows([(Key::from("list"), 0..3)]);
    rt.send(Msg::Dup);
    assert!(rt.last_error().is_some());
}

#[test]
fn the_window_is_clamped_to_the_items() {
    let (mut rt, _) = rt();
    rt.set_lazy_windows([(Key::from("list"), 98..140)]);
    assert_eq!(item_keys(&rt), vec![Key::Int(198), Key::Int(199)]);
    rt.set_lazy_windows([(Key::from("list"), 300..310)]);
    assert!(item_keys(&rt).is_empty());
}

#[test]
fn the_list_is_announced_as_a_list() {
    let (mut rt, _) = rt();
    rt.set_lazy_windows([(Key::from("list"), 0..1)]);
    let s = rt.tree().semantics();
    assert_eq!(s.children[0].role, Role::List);
    assert_eq!(s.children[0].children[0].label, "item 100");
}
