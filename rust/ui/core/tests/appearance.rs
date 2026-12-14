//! El aspecto se declara en función del estado y llega al anfitrión solo
//! cuando cambia, antes del lote de parches de esa composición; el entorno
//! llega a `init` y a cada `update`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use unbound_ui::{
    App, Appearance, Ctx, DirectionMode, Env, Executor, HostSink, Runtime, ThemeMode, Ui,
};

#[derive(Default)]
struct Log(Vec<String>);

struct Host(Rc<RefCell<Log>>);

impl HostSink for Host {
    fn apply(&mut self, _batch: Vec<u8>) {
        self.0.borrow_mut().0.push("lote".into());
    }
    fn subscribe(&mut self, _id: u64, _source: &str, _args: &[u8]) {}
    fn unsubscribe(&mut self, _id: u64) {}
    fn appearance(&mut self, a: Appearance) {
        self.0.borrow_mut().0.push(format!(
            "aspecto {:?} {} {:?}",
            a.theme, a.text_scale, a.direction
        ));
    }
}

struct NoExec;
impl Executor for NoExec {
    fn execute(&self, _job: Box<dyn FnOnce() + Send>) {}
}

#[derive(Clone, Debug)]
enum Msg {
    Theme(ThemeMode),
    Scale(f32),
    Rtl,
    Label(&'static str),
}

struct Prefs {
    a: Appearance,
    label: &'static str,
    dir_seen: Option<PathBuf>,
}

impl App for Prefs {
    type Msg = Msg;
    fn init(_saved: Option<&[u8]>, ctx: &mut Ctx<Msg>) -> Self {
        Prefs {
            a: Appearance::default(),
            label: "x",
            dir_seen: ctx.env().files_dir.clone(),
        }
    }
    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        assert!(
            ctx.env().files_dir.is_some(),
            "el entorno llega también a update"
        );
        match msg {
            Msg::Theme(t) => self.a.theme = t,
            Msg::Scale(s) => self.a.text_scale = s,
            Msg::Rtl => self.a.direction = DirectionMode::Rtl,
            Msg::Label(l) => self.label = l,
        }
    }
    fn view(&self, ui: &mut Ui<Msg>) {
        ui.text("t", self.label);
    }
    fn appearance(&self) -> Appearance {
        self.a
    }
}

#[test]
fn appearance_is_sent_on_change_before_the_batch() {
    let log = Rc::new(RefCell::new(Log::default()));
    let env = Env {
        files_dir: Some("/data/x".into()),
        ..Env::default()
    };
    let mut rt = Runtime::<Prefs>::with_env(
        env,
        None,
        Box::new(Host(log.clone())),
        Arc::new(NoExec),
        Arc::new(|| {}),
    );
    assert_eq!(
        rt.app().dir_seen.as_deref(),
        Some(std::path::Path::new("/data/x"))
    );
    assert_eq!(
        log.borrow().0,
        vec!["lote"],
        "aspecto por defecto: no se envía"
    );
    rt.send(Msg::Theme(ThemeMode::Dark));
    rt.send(Msg::Theme(ThemeMode::Dark));
    rt.send(Msg::Scale(1.3));
    rt.send(Msg::Label("y"));
    rt.send(Msg::Rtl);
    assert_eq!(
        log.borrow().0,
        vec![
            "lote",
            "aspecto Dark 1 System",
            "aspecto Dark 1.3 System",
            "lote",
            "aspecto Dark 1.3 Rtl",
        ]
    );
}

#[test]
fn appearance_encoding() {
    let a = Appearance {
        theme: ThemeMode::Light,
        text_scale: 1.5,
        direction: DirectionMode::Ltr,
    };
    let e = a.encode();
    assert_eq!(e[0], 1);
    assert_eq!(f32::from_le_bytes([e[1], e[2], e[3], e[4]]), 1.5);
    assert_eq!(e[5], 1);
}
