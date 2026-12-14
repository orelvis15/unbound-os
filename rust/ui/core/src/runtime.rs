//! Ciclo de una ventana: evento → reductor → efectos → composición → parches.
//!
//! - Un dueño del estado visual por ventana; el hilo de interfaz ejecuta
//!   reductores breves y nunca espera E/S (§23 de la Parte II).
//! - Los efectos corren en un grupo acotado de trabajadores. Uno vigente por
//!   clave (`LaunchedEffect`): lanzar otro con la misma clave cancela el
//!   anterior, y el resultado de un efecto sustituido o cancelado se descarta.
//! - Las suscripciones a servicios de la plataforma se declaran en función del
//!   estado (`DisposableEffect`): el motor da de alta las nuevas y de baja las
//!   que desaparecen, exactamente una vez. Un evento de una suscripción ya
//!   retirada se descarta.
//! - Las órdenes a la plataforma (`ctx.call`: cambiar el modo del túnel,
//!   copiar al portapapeles…) se entregan al anfitrión a lo sumo una vez, en
//!   el momento en que el reductor las pide: no dependen del estado, así que
//!   no se repiten al volver de segundo plano ni al recomponer. Su resultado
//!   llega como mensaje; si la ventana se cierra antes, se descarta.
//! - El estado que debe sobrevivir a la rotación o a la muerte del proceso lo
//!   decide la app (`save`), pequeño y sin secretos (`rememberSaveable`).
//! - «Atrás» se declara según el estado (`App::back`, como `BackHandler`): el
//!   anfitrión solo intercepta el gesto mientras la app tiene un manejador; si
//!   no, el sistema hace lo suyo (en una actividad normal, cerrarla).
//! - Una app puede mover una lista perezosa (`ctx.scroll_to_item`, como
//!   `LazyListState.scrollToItem`): se aplica en la siguiente colocación,
//!   sobre la lista ya recompuesta con el estado nuevo.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::env::{Appearance, Env};
use crate::id::NodeId;
use crate::patch::encode;
use crate::tree::{ComposeError, EventKind, Tree};
use crate::ui::Ui;

/// Una aplicación declarativa.
pub trait App: Sized + 'static {
    type Msg: Clone + Send + 'static;

    /// Estado inicial; `saved` es lo que devolvió [`App::save`] antes de una
    /// rotación o de la muerte del proceso.
    fn init(saved: Option<&[u8]>, ctx: &mut Ctx<Self::Msg>) -> Self;

    /// Reductor: aplica un mensaje. Sin E/S; el trabajo lento va a `ctx.spawn`.
    fn update(&mut self, msg: Self::Msg, ctx: &mut Ctx<Self::Msg>);

    /// Pantalla en función del estado. Sin E/S ni mutaciones.
    fn view(&self, ui: &mut Ui<Self::Msg>);

    /// Estado mínimo a conservar (con su propia versión de formato).
    fn save(&self) -> Option<Vec<u8>> {
        None
    }

    /// Aspecto de la ventana según el estado (tema, escala de texto,
    /// dirección). Por defecto, el del sistema.
    fn appearance(&self) -> Appearance {
        Appearance::default()
    }

    /// Suscripciones vigentes según el estado.
    fn subscriptions(&self) -> Vec<Subscription<Self::Msg>> {
        Vec::new()
    }

    /// Manejador de «atrás» según el estado, como `BackHandler(enabled) {
    /// onBack() }`: mientras devuelva un mensaje, el anfitrión intercepta el
    /// gesto y lo envía; con `None`, «atrás» es del sistema.
    fn back(&self) -> Option<Self::Msg> {
        None
    }
}

/// Aviso de cancelación para un efecto en curso.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}

type Task<M> = Box<dyn FnOnce(&CancelToken) -> Option<M> + Send>;

type CallMap<M> = Box<dyn FnOnce(CallResult) -> Option<M>>;

enum Cmd<M> {
    Spawn {
        key: String,
        task: Task<M>,
    },
    Cancel(String),
    Call {
        target: String,
        args: Vec<u8>,
        map: CallMap<M>,
    },
    ScrollTo(ScrollRequest),
}

/// Petición de llevar una lista perezosa (por su clave) a un elemento, como
/// `LazyListState.scrollToItem(index, scrollOffset)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollRequest {
    pub list: crate::Key,
    pub index: usize,
    /// Píxeles que el elemento queda por encima del borde de la lista.
    pub offset: i32,
}

/// Resultado de una orden a la plataforma ([`Ctx::call`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallResult {
    /// La capacidad respondió (formato propio de cada una).
    Ok(Vec<u8>),
    /// No existe la capacidad o su servicio no estaba disponible: la orden no
    /// se ejecutó.
    Unavailable,
}

/// Órdenes que un reductor deja para el motor.
pub struct Ctx<M> {
    cmds: Vec<Cmd<M>>,
    env: Arc<Env>,
}

impl<M> Ctx<M> {
    fn new(env: Arc<Env>) -> Self {
        Ctx {
            cmds: Vec::new(),
            env,
        }
    }

    /// Entorno del dispositivo (carpeta de datos, idioma, modo oscuro).
    pub fn env(&self) -> &Env {
        &self.env
    }

    /// Lanza `task` fuera del hilo de interfaz. Si ya había un efecto con esa
    /// clave se cancela y su resultado se descartará.
    pub fn spawn(
        &mut self,
        key: impl Into<String>,
        task: impl FnOnce(&CancelToken) -> Option<M> + Send + 'static,
    ) {
        self.cmds.push(Cmd::Spawn {
            key: key.into(),
            task: Box::new(task),
        });
    }

    pub fn cancel(&mut self, key: impl Into<String>) {
        self.cmds.push(Cmd::Cancel(key.into()));
    }

    /// Orden de una sola vez a una capacidad del anfitrión (p. ej.
    /// `unbound.tunnel.setMode`). El anfitrión la ejecuta exactamente una vez
    /// y `on_result` traduce su respuesta en un mensaje; si la ventana se
    /// cierra antes, la respuesta se descarta.
    pub fn call(
        &mut self,
        target: impl Into<String>,
        args: Vec<u8>,
        on_result: impl FnOnce(CallResult) -> Option<M> + 'static,
    ) {
        self.cmds.push(Cmd::Call {
            target: target.into(),
            args,
            map: Box::new(on_result),
        });
    }

    /// Lleva la lista perezosa `list` al elemento `index` (con `offset`
    /// píxeles ya desplazados), como `LazyListState.scrollToItem`. Se aplica
    /// en la siguiente colocación, después de recomponer con el estado que
    /// deje este reductor.
    pub fn scroll_to_item(&mut self, list: impl Into<crate::Key>, index: usize, offset: i32) {
        self.cmds.push(Cmd::ScrollTo(ScrollRequest {
            list: list.into(),
            index,
            offset,
        }));
    }
}

/// Evento de un servicio de la plataforma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    /// Instantánea o dato del servicio.
    Data(Vec<u8>),
    /// Se perdió el servicio (murió, se desvinculó o se cerró el perfil). Lo
    /// mostrado deja de estar verificado hasta el siguiente `Data`.
    Lost,
}

/// Suscripción declarada por la app.
pub struct Subscription<M> {
    pub key: String,
    /// Capacidad del anfitrión, p. ej. `unbound.tunnel.status`.
    pub source: String,
    pub args: Vec<u8>,
    pub map: Rc<dyn Fn(PlatformEvent) -> Option<M>>,
}

impl<M> Subscription<M> {
    pub fn platform(
        key: impl Into<String>,
        source: impl Into<String>,
        args: Vec<u8>,
        map: impl Fn(PlatformEvent) -> Option<M> + 'static,
    ) -> Self {
        Subscription {
            key: key.into(),
            source: source.into(),
            args,
            map: Rc::new(map),
        }
    }
}

/// Ejecuta trabajos fuera del hilo de interfaz.
pub trait Executor: Send + Sync {
    fn execute(&self, job: Box<dyn FnOnce() + Send>);
}

/// Grupo fijo de hilos compartido por el proceso.
pub struct ThreadPool {
    tx: Mutex<std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>>,
}

impl ThreadPool {
    pub fn new(threads: usize) -> ThreadPool {
        let (tx, rx) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..threads.max(1) {
            let rx = rx.clone();
            std::thread::Builder::new()
                .name(format!("unbound-ui-{i}"))
                .spawn(move || {
                    loop {
                        let job = match rx.lock() {
                            Ok(r) => r.recv(),
                            Err(_) => return,
                        };
                        match job {
                            // Un pánico en un efecto no debe matar al trabajador.
                            Ok(job) => {
                                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                            }
                            Err(_) => return,
                        }
                    }
                })
                .expect("hilo de trabajo");
        }
        ThreadPool { tx: Mutex::new(tx) }
    }
}

impl Executor for ThreadPool {
    fn execute(&self, job: Box<dyn FnOnce() + Send>) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(job);
        }
    }
}

/// Lo que el motor pide al anfitrión.
pub trait HostSink {
    /// Aplica un lote de parches (formato de [`crate::patch`]).
    fn apply(&mut self, batch: Vec<u8>);
    fn subscribe(&mut self, id: u64, source: &str, args: &[u8]);
    fn unsubscribe(&mut self, id: u64);
    /// La app cambió su aspecto; llega antes del lote de esa composición.
    fn appearance(&mut self, _appearance: Appearance) {}
    /// Orden de una sola vez ([`Ctx::call`]); el anfitrión responde con
    /// [`Runtime::call_result`] y el mismo `id`. Sin anfitrión que la atienda,
    /// la orden queda sin respuesta.
    fn call(&mut self, _id: u64, _target: &str, _args: &[u8]) {}
    /// La app empieza (`true`) o deja de atender «atrás» ([`App::back`]).
    /// Llega antes del lote de esa composición.
    fn back_handler(&mut self, _enabled: bool) {}
}

struct Done<M> {
    key: String,
    generation: u64,
    msg: Option<M>,
}

/// Contadores para pruebas y diagnóstico.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub messages: u64,
    pub compositions: u64,
    pub batches: u64,
    /// Eventos de nodos que ya no existen, deshabilitados o sin manejador
    /// (también un «atrás» que llega cuando la app ya no lo atiende).
    pub dropped_events: u64,
    /// Resultados de efectos cancelados o sustituidos.
    pub stale_results: u64,
    /// Eventos de suscripciones retiradas.
    pub stale_platform_events: u64,
    /// Respuestas a órdenes desconocidas o ya respondidas.
    pub stale_call_results: u64,
    pub compose_errors: u64,
}

struct ActiveSub<M> {
    id: u64,
    source: String,
    args: Vec<u8>,
    map: Rc<dyn Fn(PlatformEvent) -> Option<M>>,
}

pub struct Runtime<A: App> {
    app: A,
    tree: Tree<A::Msg>,
    host: Box<dyn HostSink>,
    executor: Arc<dyn Executor>,
    mailbox: Arc<Mutex<Vec<Done<A::Msg>>>>,
    waker: Arc<dyn Fn() + Send + Sync>,
    effects: HashMap<String, (u64, CancelToken)>,
    next_effect: u64,
    subs: HashMap<String, ActiveSub<A::Msg>>,
    sub_keys: HashMap<u64, String>,
    next_sub: u64,
    calls: HashMap<u64, CallMap<A::Msg>>,
    next_call: u64,
    queue: VecDeque<A::Msg>,
    last_error: Option<ComposeError>,
    stats: Stats,
    destroyed: bool,
    env: Arc<Env>,
    appearance: Appearance,
    /// Qué índices compone cada lista perezosa (lo decide la medida).
    lazy: crate::ui::LazyWindows,
    /// Último estado de «atrás» comunicado al anfitrión.
    back_enabled: bool,
    /// Desplazamientos pedidos por la app, para la siguiente colocación.
    scrolls: Vec<ScrollRequest>,
}

impl<A: App> Runtime<A> {
    /// Crea la ventana y publica la primera composición. `waker` debe pedir al
    /// hilo de interfaz que llame a [`Runtime::drain`] (en Android, un `post`).
    pub fn new(
        saved: Option<&[u8]>,
        host: Box<dyn HostSink>,
        executor: Arc<dyn Executor>,
        waker: Arc<dyn Fn() + Send + Sync>,
    ) -> Runtime<A> {
        Runtime::with_env(Env::default(), saved, host, executor, waker)
    }

    /// Como [`Runtime::new`], con el entorno del dispositivo.
    pub fn with_env(
        env: Env,
        saved: Option<&[u8]>,
        host: Box<dyn HostSink>,
        executor: Arc<dyn Executor>,
        waker: Arc<dyn Fn() + Send + Sync>,
    ) -> Runtime<A> {
        let env = Arc::new(env);
        let mut ctx = Ctx::new(env.clone());
        let app = A::init(saved, &mut ctx);
        let mut rt = Runtime {
            app,
            tree: Tree::new(),
            lazy: Default::default(),
            host,
            executor,
            mailbox: Arc::new(Mutex::new(Vec::new())),
            waker,
            effects: HashMap::new(),
            next_effect: 0,
            subs: HashMap::new(),
            sub_keys: HashMap::new(),
            next_sub: 0,
            calls: HashMap::new(),
            next_call: 0,
            queue: VecDeque::new(),
            last_error: None,
            stats: Stats::default(),
            destroyed: false,
            env,
            appearance: Appearance::default(),
            back_enabled: false,
            scrolls: Vec::new(),
        };
        rt.run_cmds(ctx);
        rt.settle();
        rt
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    /// Fija qué índices compone cada lista perezosa (por su clave) y
    /// recompone si alguna ventana cambió. Lo llama la medida cuando le faltan
    /// elementos o le sobran muchos. Devuelve si se publicó un lote nuevo.
    pub fn set_lazy_windows(
        &mut self,
        windows: impl IntoIterator<Item = (crate::Key, std::ops::Range<usize>)>,
    ) -> bool {
        if self.destroyed {
            return false;
        }
        let mut changed = false;
        {
            let mut map = self.lazy.borrow_mut();
            for (key, range) in windows {
                if map.get(&key) != Some(&range) {
                    map.insert(key, range);
                    changed = true;
                }
            }
        }
        if !changed {
            return false;
        }
        let before = self.tree.version();
        self.render();
        self.tree.version() != before
    }

    /// Ventana de composición vigente de una lista perezosa.
    pub fn lazy_window(&self, key: &crate::Key) -> Option<std::ops::Range<usize>> {
        self.lazy.borrow().get(key).cloned()
    }

    pub fn tree(&self) -> &Tree<A::Msg> {
        &self.tree
    }

    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    pub fn last_error(&self) -> Option<&ComposeError> {
        self.last_error.as_ref()
    }

    /// Evento de entrada o de accesibilidad sobre un nodo («atrás» va a la
    /// ventana, sea cual sea `target`).
    pub fn event(&mut self, target: u64, kind: EventKind) {
        if self.destroyed {
            return;
        }
        if kind == EventKind::Back {
            return self.back();
        }
        match self.tree.handler(NodeId::from_u64(target), &kind) {
            Some(msg) => {
                self.queue.push_back(msg);
                self.process();
            }
            None => self.stats.dropped_events += 1,
        }
    }

    /// «Atrás» de la ventana: el mensaje de [`App::back`] en este momento. Si
    /// la app ya no lo atiende (llegó tarde), se descarta.
    pub fn back(&mut self) {
        if self.destroyed {
            return;
        }
        match self.app.back() {
            Some(msg) => {
                self.queue.push_back(msg);
                self.process();
            }
            None => self.stats.dropped_events += 1,
        }
    }

    /// Desplazamientos que la app pidió desde la última vez, en orden; los
    /// aplica quien mide (en Android, la ventana).
    pub fn take_scroll_requests(&mut self) -> Vec<ScrollRequest> {
        std::mem::take(&mut self.scrolls)
    }

    /// Mensaje directo (pruebas, o acciones del anfitrión).
    pub fn send(&mut self, msg: A::Msg) {
        if self.destroyed {
            return;
        }
        self.queue.push_back(msg);
        self.process();
    }

    /// Evento de una suscripción de la plataforma.
    pub fn platform_event(&mut self, sub_id: u64, ev: PlatformEvent) {
        if self.destroyed {
            return;
        }
        let Some(key) = self.sub_keys.get(&sub_id) else {
            self.stats.stale_platform_events += 1;
            return;
        };
        let map = self.subs.get(key).map(|s| s.map.clone());
        if let Some(msg) = map.and_then(|m| m(ev)) {
            self.queue.push_back(msg);
            self.process();
        }
    }

    /// Respuesta del anfitrión a una orden ([`Ctx::call`]). Cada orden se
    /// responde una vez; una respuesta repetida o desconocida se descarta.
    pub fn call_result(&mut self, id: u64, result: CallResult) {
        if self.destroyed {
            return;
        }
        let Some(map) = self.calls.remove(&id) else {
            self.stats.stale_call_results += 1;
            return;
        };
        if let Some(msg) = map(result) {
            self.queue.push_back(msg);
        }
        self.process();
    }

    /// Órdenes enviadas al anfitrión que aún no tienen respuesta.
    pub fn pending_calls(&self) -> usize {
        self.calls.len()
    }

    /// Recoge en el hilo de interfaz los resultados de los efectos.
    pub fn drain(&mut self) {
        if self.destroyed {
            return;
        }
        let done = std::mem::take(&mut *self.mailbox.lock().unwrap_or_else(|e| e.into_inner()));
        for d in done {
            let current = self.effects.get(&d.key).map(|(g, _)| *g);
            if current != Some(d.generation) {
                self.stats.stale_results += 1;
                continue;
            }
            self.effects.remove(&d.key);
            if let Some(msg) = d.msg {
                self.queue.push_back(msg);
            }
        }
        self.process();
    }

    /// Estado a guardar (rotación, muerte del proceso).
    pub fn save(&self) -> Option<Vec<u8>> {
        self.app.save()
    }

    /// Cierre de la ventana: cancela efectos y retira suscripciones.
    pub fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        for (_, (_, token)) in self.effects.drain() {
            token.cancel();
        }
        let mut ids: Vec<u64> = self.subs.values().map(|s| s.id).collect();
        ids.sort_unstable();
        for id in ids {
            self.host.unsubscribe(id);
        }
        self.subs.clear();
        self.sub_keys.clear();
        // Las respuestas que lleguen después se descartan.
        self.calls.clear();
    }

    fn process(&mut self) {
        while let Some(msg) = self.queue.pop_front() {
            self.stats.messages += 1;
            let mut ctx = Ctx::new(self.env.clone());
            self.app.update(msg, &mut ctx);
            self.run_cmds(ctx);
        }
        self.settle();
    }

    /// Suscripciones y composición tras procesar mensajes.
    fn settle(&mut self) {
        self.sync_subscriptions();
        let a = self.app.appearance();
        if a != self.appearance {
            self.appearance = a;
            self.host.appearance(a);
        }
        let back = self.app.back().is_some();
        if back != self.back_enabled {
            self.back_enabled = back;
            self.host.back_handler(back);
        }
        self.render();
    }

    fn render(&mut self) {
        let mut ui = Ui::with_windows(self.lazy.clone());
        self.app.view(&mut ui);
        self.stats.compositions += 1;
        match self.tree.reconcile(ui.children) {
            Ok(patches) if patches.is_empty() => {}
            Ok(patches) => {
                self.last_error = None;
                self.stats.batches += 1;
                self.host.apply(encode(self.tree.version(), &patches));
            }
            Err(e) => {
                self.stats.compose_errors += 1;
                self.last_error = Some(e);
            }
        }
    }

    fn run_cmds(&mut self, ctx: Ctx<A::Msg>) {
        for cmd in ctx.cmds {
            match cmd {
                Cmd::Cancel(key) => {
                    if let Some((_, token)) = self.effects.remove(&key) {
                        token.cancel();
                    }
                }
                Cmd::ScrollTo(r) => self.scrolls.push(r),
                Cmd::Call { target, args, map } => {
                    self.next_call += 1;
                    let id = self.next_call;
                    self.calls.insert(id, map);
                    self.host.call(id, &target, &args);
                }
                Cmd::Spawn { key, task } => {
                    if let Some((_, token)) = self.effects.remove(&key) {
                        token.cancel();
                    }
                    self.next_effect += 1;
                    let generation = self.next_effect;
                    let token = CancelToken::default();
                    self.effects
                        .insert(key.clone(), (generation, token.clone()));
                    let mailbox = self.mailbox.clone();
                    let waker = self.waker.clone();
                    self.executor.execute(Box::new(move || {
                        let msg = task(&token);
                        if token.is_cancelled() {
                            return;
                        }
                        mailbox
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(Done {
                                key,
                                generation,
                                msg,
                            });
                        waker();
                    }));
                }
            }
        }
    }

    fn sync_subscriptions(&mut self) {
        let wanted = self.app.subscriptions();
        let mut keep: HashMap<String, Subscription<A::Msg>> = HashMap::with_capacity(wanted.len());
        for s in wanted {
            keep.insert(s.key.clone(), s);
        }
        // Bajas: claves que ya no están o cuya fuente o argumentos cambiaron.
        let mut gone: Vec<(String, u64)> = self
            .subs
            .iter()
            .filter(|(k, a)| {
                keep.get(*k)
                    .is_none_or(|w| w.source != a.source || w.args != a.args)
            })
            .map(|(k, a)| (k.clone(), a.id))
            .collect();
        gone.sort_by_key(|(_, id)| *id);
        for (key, id) in gone {
            self.subs.remove(&key);
            self.sub_keys.remove(&id);
            self.host.unsubscribe(id);
        }
        // Altas, en orden de clave (determinista); las vigentes solo actualizan
        // la función de traducción.
        let mut keys: Vec<String> = keep.keys().cloned().collect();
        keys.sort();
        for key in keys {
            let s = keep.remove(&key).expect("clave presente");
            if let Some(active) = self.subs.get_mut(&key) {
                active.map = s.map;
                continue;
            }
            self.next_sub += 1;
            let id = self.next_sub;
            self.host.subscribe(id, &s.source, &s.args);
            self.sub_keys.insert(id, key.clone());
            self.subs.insert(
                key,
                ActiveSub {
                    id,
                    source: s.source,
                    args: s.args,
                    map: s.map,
                },
            );
        }
    }
}

impl<A: App> Drop for Runtime<A> {
    fn drop(&mut self) {
        self.destroy();
    }
}
