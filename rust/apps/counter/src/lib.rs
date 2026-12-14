//! UI-1 (Parte II §25): contador con ventana, fuente y botón accesible.
//!
//! Prueba decisiva: tocar físicamente, rotar, suspender y recuperar. Además
//! (§30) una recomposición idéntica no programa dibujo: el latido recompone
//! cada 500 ms sin cambiar nada visible y no debe producir fotogramas.
//!
//! Referencia A (Jetpack Compose) con la misma pantalla:
//! `tests/reference/counter-compose`.

use std::time::Duration;

use unbound_ui::{App, Arrangement, CancelToken, Ctx, Horizontal, Modifier, TextStyle, Ui};

/// Formato del estado guardado (versión 1): `[1, cuenta: u32 LE]`.
const SAVE_V1: u8 = 1;
/// Intervalo del latido de prueba.
pub const BEAT: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Add,
    Reset,
    /// Latido: cuenta sin cambiar nada visible.
    Beat,
}

#[derive(Debug, Default)]
pub struct Counter {
    pub count: u32,
    /// No se muestra: sirve para comprobar que recomponer no dibuja.
    pub beats: u64,
}

fn schedule_beat(ctx: &mut Ctx<Msg>) {
    ctx.spawn("beat", |t: &CancelToken| {
        // Espera en tramos cortos para atender la cancelación enseguida.
        let mut left = BEAT;
        while !left.is_zero() {
            if t.is_cancelled() {
                return None;
            }
            let step = left.min(Duration::from_millis(50));
            std::thread::sleep(step);
            left -= step;
        }
        Some(Msg::Beat)
    });
}

impl App for Counter {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, ctx: &mut Ctx<Msg>) -> Self {
        let count = match saved {
            Some([SAVE_V1, a, b, c, d]) => u32::from_le_bytes([*a, *b, *c, *d]),
            _ => 0,
        };
        schedule_beat(ctx);
        Counter { count, beats: 0 }
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Add => self.count = self.count.saturating_add(1),
            Msg::Reset => self.count = 0,
            Msg::Beat => {
                self.beats += 1;
                schedule_beat(ctx);
            }
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.column("main", |ui| {
            ui.text("title", "Contador")
                .style(TextStyle::Headline)
                .heading()
                .test_tag("title");
            ui.text("count", self.count.to_string())
                .style(TextStyle::Headline)
                .description(format!("Valor: {}", self.count))
                .live_region()
                .test_tag("count")
                .modifier(Modifier::new().padding_xy(0.0, 16.0));
            ui.row("actions", |ui| {
                ui.button("add", "Sumar", Msg::Add).test_tag("add");
                ui.button("reset", "Reiniciar", Msg::Reset)
                    .enabled(self.count > 0)
                    .test_tag("reset");
            })
            .arrangement(Arrangement::SpacedBy(unbound_ui::dp(12.0)));
        })
        .modifier(Modifier::new().fill_max_size().padding(24.0))
        .arrangement(Arrangement::Center)
        .horizontal(Horizontal::CenterHorizontally);
    }

    fn save(&self) -> Option<Vec<u8>> {
        let mut v = vec![SAVE_V1];
        v.extend_from_slice(&self.count.to_le_bytes());
        Some(v)
    }
}

unbound_ui_android::export_app!(Counter);

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use unbound_ui::{EventKind, Executor, HostSink, Patch, Prop, Role, Runtime, decode};

    #[derive(Default)]
    struct Log(Vec<Vec<Patch>>);
    struct Host(Rc<RefCell<Log>>);
    impl HostSink for Host {
        fn apply(&mut self, b: Vec<u8>) {
            self.0.borrow_mut().0.push(decode(&b).unwrap().1);
        }
        fn subscribe(&mut self, _: u64, _: &str, _: &[u8]) {}
        fn unsubscribe(&mut self, _: u64) {}
    }
    type Job = Box<dyn FnOnce() + Send>;
    #[derive(Clone, Default)]
    struct Manual(Arc<Mutex<Vec<Job>>>);
    impl Executor for Manual {
        fn execute(&self, job: Job) {
            self.0.lock().unwrap().push(job);
        }
    }

    fn start(saved: Option<&[u8]>) -> (Runtime<Counter>, Rc<RefCell<Log>>, Manual) {
        let log = Rc::new(RefCell::new(Log::default()));
        let exec = Manual::default();
        let rt = Runtime::new(
            saved,
            Box::new(Host(log.clone())),
            Arc::new(exec.clone()),
            Arc::new(|| {}),
        );
        (rt, log, exec)
    }

    fn tap(rt: &mut Runtime<Counter>, tag: &str) {
        let id = rt.tree().find_by_tag(tag).unwrap();
        rt.event(id.to_u64(), EventKind::Click);
    }

    #[test]
    fn tap_changes_only_the_value() {
        let (mut rt, log, _) = start(None);
        tap(&mut rt, "add");
        let count = rt.tree().find_by_tag("count").unwrap();
        let reset = rt.tree().find_by_tag("reset").unwrap();
        let last = log.borrow().0.last().cloned().unwrap();
        assert_eq!(
            last,
            vec![
                Patch::Update {
                    id: count,
                    props: vec![
                        Prop::Text("1".into()),
                        Prop::Description(Some("Valor: 1".into()))
                    ]
                },
                Patch::Update {
                    id: reset,
                    props: vec![Prop::Enabled(true)]
                },
                Patch::Layout,
            ]
        );
    }

    #[test]
    fn heartbeat_recomposes_without_patches() {
        let (mut rt, log, _) = start(None);
        let before = log.borrow().0.len();
        for _ in 0..3 {
            rt.send(Msg::Beat);
        }
        assert_eq!(rt.app().beats, 3);
        assert_eq!(
            log.borrow().0.len(),
            before,
            "recomponer sin cambios no emite lotes"
        );
        assert!(rt.stats().compositions >= 4);
    }

    #[test]
    fn saved_value_survives_recreation_and_bad_state_is_ignored() {
        let (mut rt, _, _) = start(None);
        tap(&mut rt, "add");
        tap(&mut rt, "add");
        let saved = rt.save().unwrap();
        assert_eq!(saved, vec![1, 2, 0, 0, 0]);
        let (rt2, _, _) = start(Some(&saved));
        assert_eq!(rt2.app().count, 2);
        let (rt3, _, _) = start(Some(&[9, 9]));
        assert_eq!(rt3.app().count, 0, "formato desconocido: estado inicial");
    }

    #[test]
    fn semantics_expose_heading_live_value_and_buttons() {
        let (rt, _, _) = start(None);
        let s = rt.tree().semantics();
        let title = s.find("title").unwrap();
        assert!(title.heading);
        let count = s.find("count").unwrap();
        assert_eq!(
            (count.label.as_str(), count.live_region),
            ("Valor: 0", true)
        );
        let add = s.find("add").unwrap();
        assert_eq!(
            (add.role, add.clickable, add.label.as_str()),
            (Role::Button, true, "Sumar")
        );
        let reset = s.find("reset").unwrap();
        assert!(
            !reset.enabled && !reset.clickable,
            "reiniciar deshabilitado en 0"
        );
    }

    #[test]
    fn beat_effect_reschedules_and_stops_on_destroy() {
        let (mut rt, _, exec) = start(None);
        assert_eq!(
            exec.0.lock().unwrap().len(),
            1,
            "latido programado al iniciar"
        );
        rt.destroy();
        let jobs = std::mem::take(&mut *exec.0.lock().unwrap());
        for j in jobs {
            j();
        }
        rt.drain();
        assert_eq!(rt.app().beats, 0);
    }
}
