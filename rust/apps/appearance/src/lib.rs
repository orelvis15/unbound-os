//! APP-2 (Parte II §25): preferencias de aspecto.
//!
//! Prueba decisiva: restaurar escala, idioma y tema tras la muerte del
//! proceso. Reglas:
//!
//! - Las preferencias viven en `files_dir/appearance.bin`, escrito con
//!   [`AtomicFile`] fuera del hilo de interfaz: un corte a mitad de escritura
//!   deja el valor anterior, nunca uno a medias.
//! - Las escrituras se serializan y solo la última pedida llega al disco: dos
//!   cambios seguidos no pueden terminar con el primero guardado.
//! - `AtomicFile` no sincroniza, igual que en AOSP: una lectura durante una
//!   escritura borra el `.new` a medias. Lecturas y escrituras del archivo
//!   pasan por un cerrojo de proceso ([`FILE_LOCK`]), también entre dos
//!   ventanas de la misma app.
//! - Al arrancar se leen fuera del hilo de interfaz; hasta entonces no se
//!   pinta nada (sin parpadeo de un tema que no es el elegido). Tras una
//!   rotación se usa el estado guardado de la ventana y no hace falta leer.
//! - El aspecto (tema, escala, dirección) se declara con
//!   [`App::appearance`]; el árabe va de derecha a izquierda.

pub mod prefs;
pub mod strings;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use unbound_ui::storage::AtomicFile;
use unbound_ui::{
    App, Appearance, Arrangement, CancelToken, Ctx, Modifier, TextStyle, ThemeMode, Ui, dp,
};

use prefs::{FILE_NAME, Lang, Prefs, Size};
use strings::{LANGUAGE_NAMES, strings};

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Loaded(Option<Prefs>),
    Theme(ThemeMode),
    Size(Size),
    Lang(Lang),
    Saved(bool),
}

/// Cerrojo de todas las operaciones sobre el archivo de preferencias.
static FILE_LOCK: Mutex<()> = Mutex::new(());

fn file_lock() -> std::sync::MutexGuard<'static, ()> {
    FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lee las preferencias guardadas; `None` si no hay o no se entienden.
pub fn read_prefs(path: &std::path::Path) -> Option<Prefs> {
    let _guard = file_lock();
    AtomicFile::new(path)
        .read()
        .ok()
        .flatten()
        .and_then(|b| Prefs::decode(&b))
}

/// Descarta las escrituras que ya no son la última pedida.
#[derive(Default)]
struct Saver {
    latest: AtomicU64,
}

pub struct Appearances {
    /// `None` mientras se leen las preferencias.
    pub prefs: Option<Prefs>,
    pub save_failed: bool,
    file: Option<PathBuf>,
    saver: Arc<Saver>,
    /// Idioma por defecto si no hay nada guardado.
    default_lang: Lang,
}

impl Appearances {
    fn save(&self, ctx: &mut Ctx<Msg>) {
        let (Some(path), Some(p)) = (self.file.clone(), self.prefs) else {
            return;
        };
        let version = self.saver.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let saver = self.saver.clone();
        // Clave por versión: no se cancela una escritura en curso; la
        // comprobación bajo el cerrojo descarta las que ya no son la última.
        ctx.spawn(format!("save-{version}"), move |_t: &CancelToken| {
            let _guard = file_lock();
            if saver.latest.load(Ordering::SeqCst) != version {
                return None;
            }
            Some(Msg::Saved(AtomicFile::new(path).write(&p.encode()).is_ok()))
        });
    }
}

impl App for Appearances {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, ctx: &mut Ctx<Msg>) -> Self {
        let file = ctx.env().files_dir.as_ref().map(|d| d.join(FILE_NAME));
        let default_lang = Lang::from_locale(&ctx.env().locale);
        let mut app = Appearances {
            prefs: saved.and_then(Prefs::decode),
            save_failed: false,
            file,
            saver: Arc::new(Saver::default()),
            default_lang,
        };
        if app.prefs.is_none() {
            match app.file.clone() {
                Some(path) => ctx.spawn("load", move |_t: &CancelToken| {
                    Some(Msg::Loaded(read_prefs(&path)))
                }),
                None => {
                    app.prefs = Some(Prefs {
                        lang: default_lang,
                        ..Prefs::default()
                    })
                }
            }
        }
        app
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Loaded(p) => {
                if self.prefs.is_none() {
                    self.prefs = Some(p.unwrap_or(Prefs {
                        lang: self.default_lang,
                        ..Prefs::default()
                    }));
                }
            }
            Msg::Theme(t) => {
                if let Some(p) = &mut self.prefs
                    && p.theme != t
                {
                    p.theme = t;
                    self.save(ctx);
                }
            }
            Msg::Size(s) => {
                if let Some(p) = &mut self.prefs
                    && p.size != s
                {
                    p.size = s;
                    self.save(ctx);
                }
            }
            Msg::Lang(l) => {
                if let Some(p) = &mut self.prefs
                    && p.lang != l
                {
                    p.lang = l;
                    self.save(ctx);
                }
            }
            Msg::Saved(ok) => self.save_failed = !ok,
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        let Some(p) = self.prefs else {
            // Aún sin leer: nada que pintar (ver la documentación del módulo).
            return;
        };
        let s = strings(p.lang);
        ui.vertical_scroll("screen", |ui| {
            ui.text("title", s.title)
                .style(TextStyle::Headline)
                .heading()
                .test_tag("title");
            section(ui, "theme-title", s.theme);
            group(ui, "theme-group", |ui| {
                for (key, label, t) in [
                    ("theme-system", s.theme_system, ThemeMode::System),
                    ("theme-light", s.theme_light, ThemeMode::Light),
                    ("theme-dark", s.theme_dark, ThemeMode::Dark),
                ] {
                    option(ui, key, label, p.theme == t, Msg::Theme(t));
                }
            });
            section(ui, "size-title", s.size);
            group(ui, "size-group", |ui| {
                for (key, label, z) in [
                    ("size-normal", s.size_normal, Size::Normal),
                    ("size-large", s.size_large, Size::Large),
                    ("size-larger", s.size_larger, Size::Larger),
                ] {
                    option(ui, key, label, p.size == z, Msg::Size(z));
                }
            });
            section(ui, "lang-title", s.language);
            group(ui, "lang-group", |ui| {
                for (lang, name) in LANGUAGE_NAMES {
                    let key = match lang {
                        Lang::Es => "lang-es",
                        Lang::En => "lang-en",
                        Lang::Ar => "lang-ar",
                    };
                    option(ui, key, name, p.lang == lang, Msg::Lang(lang));
                }
            });
            section(ui, "preview-title", s.preview);
            ui.text("preview", s.preview_text).test_tag("preview");
            if self.save_failed {
                ui.text("save-error", s.save_error)
                    .live_region()
                    .test_tag("save-error");
            }
        })
        .modifier(Modifier::new().fill_max_size().padding(24.0))
        .arrangement(Arrangement::SpacedBy(dp(4.0)));
    }

    fn save(&self) -> Option<Vec<u8>> {
        self.prefs.map(|p| p.encode())
    }

    fn appearance(&self) -> Appearance {
        match self.prefs {
            Some(p) => Appearance {
                theme: p.theme,
                text_scale: p.size.scale(),
                direction: p.lang.direction(),
            },
            None => Appearance::default(),
        }
    }
}

fn section(ui: &mut Ui<Msg>, key: &'static str, label: &str) {
    ui.text(key, label)
        .style(TextStyle::Title)
        .heading()
        .modifier(Modifier::new().padding_each(0.0, 16.0, 0.0, 4.0));
}

/// Opciones de una misma elección (`Column(Modifier.selectableGroup())`).
fn group(ui: &mut Ui<Msg>, key: &'static str, content: impl FnOnce(&mut Ui<Msg>)) {
    ui.column(key, content)
        .modifier(Modifier::new().fill_max_width())
        .selectable_group()
        .test_tag(key);
}

fn option(ui: &mut Ui<Msg>, key: &'static str, label: &str, selected: bool, msg: Msg) {
    ui.radio(key, label, selected, msg)
        .modifier(Modifier::new().fill_max_width().height(56.0))
        .test_tag(key);
}

unbound_ui_android::export_app!(Appearances);

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Mutex as StdMutex;
    use unbound_ui::{Env, EventKind, Executor, HostSink, Runtime, ThreadPool};

    #[derive(Default)]
    struct Host {
        appearance: Option<Appearance>,
    }
    struct Sink(Rc<RefCell<Host>>);
    impl HostSink for Sink {
        fn apply(&mut self, _b: Vec<u8>) {}
        fn subscribe(&mut self, _id: u64, _s: &str, _a: &[u8]) {}
        fn unsubscribe(&mut self, _id: u64) {}
        fn appearance(&mut self, a: Appearance) {
            self.0.borrow_mut().appearance = Some(a);
        }
    }

    type Job = Box<dyn FnOnce() + Send>;
    /// Ejecutor manual: la prueba decide el orden de los trabajos.
    #[derive(Default, Clone)]
    struct Manual(Arc<StdMutex<Vec<Job>>>);
    impl Executor for Manual {
        fn execute(&self, job: Job) {
            self.0.lock().unwrap().push(job);
        }
    }
    impl Manual {
        fn take(&self) -> Vec<Job> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
        fn run_all(&self) {
            for j in self.take() {
                j();
            }
        }
    }

    fn tempdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "unbound-app2-{}-{tag}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn start(
        dir: &std::path::Path,
        saved: Option<&[u8]>,
        exec: &Manual,
    ) -> (Runtime<Appearances>, Rc<RefCell<Host>>) {
        let host = Rc::new(RefCell::new(Host::default()));
        let env = Env {
            files_dir: Some(dir.to_path_buf()),
            locale: "es-ES".into(),
            ..Env::default()
        };
        let rt = Runtime::with_env(
            env,
            saved,
            Box::new(Sink(host.clone())),
            Arc::new(exec.clone()),
            Arc::new(|| {}),
        );
        (rt, host)
    }

    fn tap(rt: &mut Runtime<Appearances>, tag: &str) {
        let id = rt.tree().find_by_tag(tag).unwrap();
        rt.event(id.to_u64(), EventKind::Click);
    }

    fn shown(rt: &Runtime<Appearances>, tag: &str) -> Option<String> {
        let id = rt.tree().find_by_tag(tag)?;
        Some(rt.tree().props(id)?.text.clone())
    }

    #[test]
    fn nothing_is_drawn_until_prefs_are_read_then_defaults_follow_the_locale() {
        let dir = tempdir("defaults");
        let exec = Manual::default();
        let (mut rt, host) = start(&dir, None, &exec);
        assert_eq!(rt.tree().len(), 1, "solo la raíz");
        exec.run_all();
        rt.drain();
        assert_eq!(shown(&rt, "title").as_deref(), Some("Aspecto"));
        assert_eq!(
            rt.tree().semantics().find("theme-system").unwrap().checked,
            Some(true)
        );
        // Español: de izquierda a derecha y sin cambio de escala.
        let a = host.borrow().appearance.unwrap();
        assert_eq!(
            (a.text_scale, a.direction),
            (1.0, unbound_ui::DirectionMode::Ltr)
        );
    }

    #[test]
    fn choices_survive_process_death_through_the_file() {
        let dir = tempdir("restore");
        let exec = Manual::default();
        {
            let (mut rt, host) = start(&dir, None, &exec);
            exec.run_all();
            rt.drain();
            tap(&mut rt, "theme-dark");
            tap(&mut rt, "size-larger");
            tap(&mut rt, "lang-ar");
            exec.run_all();
            rt.drain();
            assert!(!rt.app().save_failed);
            let a = host.borrow().appearance.unwrap();
            assert_eq!(a.theme, ThemeMode::Dark);
            assert_eq!(a.text_scale, 1.3);
            assert_eq!(a.direction, unbound_ui::DirectionMode::Rtl);
            assert_eq!(shown(&rt, "title").as_deref(), Some("المظهر"));
        }
        // Proceso nuevo, sin estado de ventana: todo sale del archivo.
        let (mut rt, host) = start(&dir, None, &exec);
        exec.run_all();
        rt.drain();
        let p = rt.app().prefs.unwrap();
        assert_eq!(
            (p.theme, p.size, p.lang),
            (ThemeMode::Dark, Size::Larger, Lang::Ar)
        );
        assert_eq!(host.borrow().appearance.unwrap().text_scale, 1.3);
        assert_eq!(
            shown(&rt, "preview").as_deref(),
            Some("هكذا سيظهر النص في تطبيقات Unbound.")
        );
    }

    #[test]
    fn rotation_uses_window_state_without_reading_the_file() {
        let dir = tempdir("rotate");
        let exec = Manual::default();
        let saved = Prefs {
            theme: ThemeMode::Light,
            size: Size::Large,
            lang: Lang::En,
        }
        .encode();
        let (rt, host) = start(&dir, Some(&saved), &exec);
        assert!(exec.take().is_empty(), "no hace falta leer");
        assert_eq!(shown(&rt, "title").as_deref(), Some("Appearance"));
        assert_eq!(host.borrow().appearance.unwrap().theme, ThemeMode::Light);
    }

    #[test]
    fn only_the_last_requested_write_reaches_the_disk() {
        let dir = tempdir("order");
        let exec = Manual::default();
        let (mut rt, _) = start(&dir, None, &exec);
        exec.run_all();
        rt.drain();
        tap(&mut rt, "theme-light");
        tap(&mut rt, "theme-dark");
        // Se ejecutan al revés: la escritura vieja llega la última.
        let mut jobs = exec.take();
        jobs.reverse();
        for j in jobs {
            j();
        }
        rt.drain();
        let on_disk = AtomicFile::new(dir.join(FILE_NAME))
            .read()
            .unwrap()
            .unwrap();
        assert_eq!(Prefs::decode(&on_disk).unwrap().theme, ThemeMode::Dark);
    }

    #[test]
    fn a_failed_write_is_reported_and_a_corrupt_file_means_defaults() {
        let dir = tempdir("fail");
        std::fs::write(dir.join(FILE_NAME), b"\x07garbage").unwrap();
        let exec = Manual::default();
        let (mut rt, _) = start(&dir, None, &exec);
        exec.run_all();
        rt.drain();
        assert_eq!(rt.app().prefs.unwrap(), Prefs::default());
        // Un directorio donde va el .new impide escribir.
        std::fs::create_dir(dir.join(format!("{FILE_NAME}.new"))).unwrap();
        tap(&mut rt, "size-large");
        exec.run_all();
        rt.drain();
        assert!(rt.app().save_failed);
        assert!(rt.tree().find_by_tag("save-error").is_some());
    }

    #[test]
    fn real_thread_pool_end_to_end() {
        let dir = tempdir("pool");
        let host = Rc::new(RefCell::new(Host::default()));
        let env = Env {
            files_dir: Some(dir.clone()),
            ..Env::default()
        };
        let mut rt = Runtime::<Appearances>::with_env(
            env,
            None,
            Box::new(Sink(host.clone())),
            Arc::new(ThreadPool::new(2)),
            Arc::new(|| {}),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while rt.app().prefs.is_none() {
            assert!(std::time::Instant::now() < deadline, "no se leyó");
            std::thread::sleep(std::time::Duration::from_millis(5));
            rt.drain();
        }
        for tag in ["size-large", "size-larger", "size-normal", "size-larger"] {
            tap(&mut rt, tag);
        }
        // Se lee mientras el grupo escribe: sin el cerrojo, la lectura
        // borraría el `.new` a medias y la escritura fallaría.
        let path = dir.join(FILE_NAME);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            rt.drain();
            if read_prefs(&path).map(|p| p.size) == Some(Size::Larger)
                && rt.app().saver.latest.load(Ordering::SeqCst) == 4
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "no se guardó");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod semantics_tests {
    use super::*;
    use unbound_ui::{Role, Tree};

    /// Cada elección es un grupo de selección única con sus tres opciones.
    #[test]
    fn options_form_selectable_groups() {
        let app = Appearances {
            prefs: Some(Prefs::default()),
            save_failed: false,
            file: None,
            saver: Arc::new(Saver::default()),
            default_lang: Lang::Es,
        };
        let mut t: Tree<Msg> = Tree::new();
        t.compose(|ui| app.view(ui)).unwrap();
        let s = t.semantics();
        for (group, first) in [
            ("theme-group", "theme-system"),
            ("size-group", "size-normal"),
            ("lang-group", "lang-es"),
        ] {
            let g = s.find(group).unwrap();
            assert!(g.selectable_group);
            assert_eq!(g.children.len(), 3);
            assert!(g.children.iter().all(|c| c.role == Role::RadioButton));
            let selected: Vec<_> = g
                .children
                .iter()
                .filter(|c| c.checked == Some(true))
                .collect();
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0].test_tag.as_deref(), Some(first));
        }
    }
}
