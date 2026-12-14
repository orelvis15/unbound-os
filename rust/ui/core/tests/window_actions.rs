//! «Atrás» declarado por estado (`BackHandler`), pulsación larga
//! (`combinedClickable`), imágenes y desplazamientos pedidos por la app.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use unbound_ui::{
    App, Ctx, EventKind, Executor, HostSink, Kind, Patch, Prop, Role, Runtime, ScrollRequest, Ui,
    decode,
};

#[derive(Default)]
struct Log {
    batches: Vec<Vec<Patch>>,
    /// Estados de «atrás» en el orden en que llegan, intercalados con los
    /// lotes como «lote».
    order: Vec<String>,
}

struct Host(Rc<RefCell<Log>>);

impl HostSink for Host {
    fn apply(&mut self, batch: Vec<u8>) {
        let mut l = self.0.borrow_mut();
        l.batches.push(decode(&batch).expect("lote válido").1);
        l.order.push("lote".into());
    }
    fn subscribe(&mut self, _id: u64, _s: &str, _a: &[u8]) {}
    fn unsubscribe(&mut self, _id: u64) {}
    fn back_handler(&mut self, enabled: bool) {
        self.0.borrow_mut().order.push(format!("atrás {enabled}"));
    }
}

struct Inline;
impl Executor for Inline {
    fn execute(&self, job: Box<dyn FnOnce() + Send>) {
        job();
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Search(String),
    Clear,
    Favorite(u32),
    Open(u32),
    Top,
}

#[derive(Default)]
struct Launcher {
    query: String,
    favorites: Vec<u32>,
    opened: Vec<u32>,
    clears: u32,
}

impl App for Launcher {
    type Msg = Msg;

    fn init(_saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        Launcher::default()
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Search(q) => self.query = q,
            Msg::Clear => {
                self.query.clear();
                self.clears += 1;
                ctx.scroll_to_item("apps", 0, 0);
            }
            Msg::Favorite(i) => self.favorites.push(i),
            Msg::Open(i) => self.opened.push(i),
            Msg::Top => ctx.scroll_to_item("apps", 0, 0),
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.column("screen", |ui| {
            ui.text_field("search", self.query.clone(), Msg::Search)
                .test_tag("search");
            for i in 0..2u32 {
                ui.row(i as u64, |ui| {
                    ui.image("icon", format!("app:pkg{i}/.Main#0"))
                        .modifier(unbound_ui::Modifier::new().size(48.0, 48.0));
                    ui.text("label", format!("App {i}"));
                })
                .on_click(Msg::Open(i))
                .on_long_click(Msg::Favorite(i))
                .long_click_label("Añadir a favoritas")
                .test_tag(format!("app-{i}"));
            }
            ui.image("logo", "res:logo").description("Unbound");
        });
    }

    fn back(&self) -> Option<Msg> {
        (!self.query.is_empty()).then_some(Msg::Clear)
    }
}

fn rt() -> (Runtime<Launcher>, Rc<RefCell<Log>>) {
    let log = Rc::new(RefCell::new(Log::default()));
    let r = Runtime::new(
        None,
        Box::new(Host(log.clone())),
        Arc::new(Inline),
        Arc::new(|| {}),
    );
    (r, log)
}

fn tag(r: &Runtime<Launcher>, t: &str) -> u64 {
    r.tree().find_by_tag(t).expect("nodo").to_u64()
}

#[test]
fn back_is_announced_only_while_the_app_handles_it() {
    let (mut r, log) = rt();
    // Sin búsqueda la app no atiende «atrás»: nada que avisar al empezar.
    assert_eq!(log.borrow().order, vec!["lote"]);
    let field = tag(&r, "search");
    r.event(field, EventKind::TextChanged("ma".into()));
    r.event(field, EventKind::TextChanged("map".into()));
    // Se avisa una vez, antes del lote de esa composición.
    assert_eq!(
        log.borrow().order,
        vec!["lote", "atrás true", "lote", "lote"]
    );
    r.event(0, EventKind::Back);
    assert_eq!(r.app().query, "");
    assert_eq!(r.app().clears, 1);
    assert_eq!(
        log.borrow().order[4..],
        ["atrás false".to_string(), "lote".to_string()]
    );
    // Un «atrás» que llega cuando la app ya no lo atiende se descarta.
    let dropped = r.stats().dropped_events;
    r.back();
    assert_eq!(r.app().clears, 1);
    assert_eq!(r.stats().dropped_events, dropped + 1);
}

#[test]
fn back_goes_to_the_window_whatever_the_target() {
    let (mut r, _log) = rt();
    let field = tag(&r, "search");
    r.event(field, EventKind::TextChanged("x".into()));
    // El anfitrión manda «atrás» con la raíz, pero da igual el destino.
    r.event(field, EventKind::Back);
    assert_eq!(r.app().clears, 1);
}

#[test]
fn long_click_sends_its_own_message_and_a_click_does_not() {
    let (mut r, _log) = rt();
    let row = tag(&r, "app-1");
    r.event(row, EventKind::LongClick);
    r.event(row, EventKind::Click);
    assert_eq!(r.app().favorites, vec![1]);
    assert_eq!(r.app().opened, vec![1]);
    // Un nodo sin pulsación larga la descarta.
    let field = tag(&r, "search");
    let dropped = r.stats().dropped_events;
    r.event(field, EventKind::LongClick);
    assert_eq!(r.stats().dropped_events, dropped + 1);
}

#[test]
fn long_click_and_images_reach_the_patches_and_the_semantics() {
    let (r, log) = rt();
    let first = &log.borrow().batches[0];
    let row = r.tree().find_by_tag("app-0").unwrap();
    let row_props = first
        .iter()
        .find_map(|p| match p {
            Patch::Create { id, props, .. } if *id == row => Some(props.clone()),
            _ => None,
        })
        .expect("alta de la fila");
    assert!(row_props.contains(&Prop::LongClickable(true)));
    assert!(row_props.contains(&Prop::LongClickLabel(Some("Añadir a favoritas".into()))));
    let images: Vec<&Vec<Prop>> = first
        .iter()
        .filter_map(|p| match p {
            Patch::Create {
                kind: Kind::Image,
                props,
                ..
            } => Some(props),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 3);
    assert!(images[0].contains(&Prop::Image(Some("app:pkg0/.Main#0".into()))));

    let sem = r.tree().semantics();
    let row = sem.find("app-0").unwrap();
    assert!(row.clickable && row.long_clickable);
    assert_eq!(row.long_click_label.as_deref(), Some("Añadir a favoritas"));
    let logo = sem
        .walk()
        .into_iter()
        .find(|n| n.label == "Unbound")
        .unwrap();
    assert_eq!(logo.role, Role::Image);
}

#[test]
fn scroll_requests_are_kept_in_order_until_taken() {
    let (mut r, _log) = rt();
    assert!(r.take_scroll_requests().is_empty());
    r.send(Msg::Top);
    let field = tag(&r, "search");
    r.event(field, EventKind::TextChanged("x".into()));
    r.back();
    let want = ScrollRequest {
        list: "apps".into(),
        index: 0,
        offset: 0,
    };
    assert_eq!(r.take_scroll_requests(), vec![want.clone(), want]);
    assert!(r.take_scroll_requests().is_empty(), "se vacían al tomarlas");
}
