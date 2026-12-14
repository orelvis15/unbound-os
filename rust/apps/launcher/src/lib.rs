//! APP-5 (Parte II §25): lanzador opcional.
//!
//! Prueba decisiva: arranque en frío y acceso a una alternativa si falla.
//! Reglas:
//!
//! - La lista es la de `LauncherApps` para cada perfil, sin filtrar; el orden
//!   y la búsqueda son los de Launcher3, portados en [`l3`]: orden por
//!   etiqueta con la intercalación del idioma (`AppInfoComparator`) y
//!   búsqueda por inicio de palabra (`StringMatcherUtility`), con un máximo de
//!   cinco resultados y solo entre las apps que admiten búsqueda.
//! - Intro o la tecla Buscar abren el primer resultado
//!   (`launchHighlightedItem`). «Atrás» con texto en la búsqueda la vacía;
//!   Inicio la vacía, quita el foco y vuelve arriba, como `Launcher.onNewIntent`
//!   con `reset` de la búsqueda.
//! - Las favoritas (pulsación larga) se guardan en el dispositivo con
//!   [`unbound_ui::storage::AtomicFile`]; hasta leerlas no se pinta la lista,
//!   para que no salte al aparecer. El texto de la búsqueda sobrevive a una
//!   rotación; nada más se guarda en la ventana.
//! - Alternativa si falla: el lanzador no es de sistema, así que si se cae
//!   dos veces seguidas Android deja de usarlo como Inicio
//!   (`AppErrors.handleAppCrashLocked` → `clearPackagePreferredForHomeActivities`).
//!   La lista termina con un acceso a la elección de lanzador del sistema.
//! - Visibilidad de paquetes: solo las actividades de inicio (`<queries>`),
//!   sin `QUERY_ALL_PACKAGES`.

pub mod apps;
pub mod favorites;
pub mod l3;
pub mod order;
pub mod strings;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use apps::{AppEntry, AppId};
use order::Order;
use unbound_ui::platform::{self, NewIntent};
use unbound_ui::{
    App, CallResult, CancelToken, Capitalization, ColorRole, Ctx, ImeAction, KeyboardOptions,
    KeyboardType, Modifier, PlatformEvent, Subscription, TextStyle, Ui, Vertical,
};

/// Órdenes de `apps/ui-launcher/.../Launch.java`.
pub mod action {
    pub const START: &str = "unbound.launcher.start";
    pub const APP_INFO: &str = "unbound.launcher.appInfo";
    pub const HOME_SETTINGS: &str = "unbound.launcher.homeSettings";
}

/// Clave de la lista (para desplazarla desde el reductor).
pub const LIST: &str = "apps";

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Apps(PlatformEvent),
    FavoritesLoaded(Vec<AppId>),
    Saved(bool),
    Query(String),
    /// Intro o tecla Buscar del teclado.
    Submit,
    Open(AppId),
    Opened(bool),
    ToggleFavorite(AppId),
    ClearSearch,
    NewIntent(Option<NewIntent>),
    HomeSettings,
    Done,
}

/// Fila de la lista perezosa.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    FavoritesHeader,
    AllHeader,
    /// Índice en `apps`, en la sección de favoritas.
    Favorite(usize),
    /// Índice en `apps`, en la lista completa.
    App(usize),
    /// Índice en `apps`, en los resultados de una búsqueda. Sus claves son
    /// otras que las de la lista completa: al empezar o vaciar la búsqueda la
    /// lista no busca la fila que estaba arriba (como `LazyColumn` con
    /// `key`) y vuelve al principio, como Launcher3, que muestra los
    /// resultados en una lista aparte.
    Result(usize),
    NoResults,
    Footer,
}

const KEY_FAVORITES_HEADER: u64 = 1;
const KEY_ALL_HEADER: u64 = 2;
const KEY_NO_RESULTS: u64 = 3;
const KEY_FOOTER: u64 = 4;

pub struct Launcher {
    order: Order,
    /// Ordenadas; `None` hasta la primera instantánea.
    apps: Option<Rc<[AppEntry]>>,
    favorites: Option<Vec<AppId>>,
    query: String,
    rows: Rc<[Row]>,
    keys: Rc<[u64]>,
    file: Option<PathBuf>,
    /// Última escritura pedida: una más antigua que llegue tarde no la pisa.
    latest_save: Arc<AtomicU64>,
    save_failed: bool,
}

/// Estado de la ventana: `[1, búsqueda utf8]`.
const SAVE_VERSION: u8 = 1;

impl Launcher {
    pub fn apps(&self) -> &[AppEntry] {
        self.apps.as_deref().unwrap_or(&[])
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn favorites(&self) -> &[AppId] {
        self.favorites.as_deref().unwrap_or(&[])
    }

    /// Resultados de la búsqueda vigente (índices en [`Launcher::apps`]).
    pub fn results(&self) -> Vec<usize> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                Row::Result(i) => Some(*i),
                _ => None,
            })
            .collect()
    }

    fn ready(&self) -> bool {
        self.apps.is_some() && self.favorites.is_some()
    }

    fn find(&self, id: &AppId) -> Option<&AppEntry> {
        self.apps().iter().find(|a| a.same(id))
    }

    /// Rehace las filas y sus claves (solo al cambiar lista, favoritas o
    /// búsqueda, no en cada composición).
    fn rebuild(&mut self) {
        let mut rows = Vec::new();
        if self.ready() {
            let apps = self.apps();
            if self.query.is_empty() {
                let favs: Vec<usize> = self
                    .favorites()
                    .iter()
                    .filter_map(|f| apps.iter().position(|a| a.same(f)))
                    .collect();
                if !favs.is_empty() {
                    rows.push(Row::FavoritesHeader);
                    rows.extend(favs.into_iter().map(Row::Favorite));
                }
                rows.push(Row::AllHeader);
                rows.extend((0..apps.len()).map(Row::App));
                rows.push(Row::Footer);
            } else {
                let found = self.order.search(apps, &self.query);
                if found.is_empty() {
                    rows.push(Row::NoResults);
                } else {
                    rows.extend(found.into_iter().map(Row::Result));
                }
            }
        }
        let keys = row_keys(&rows, self.apps());
        self.rows = rows.into();
        self.keys = keys.into();
    }

    fn save_favorites(&self, ctx: &mut Ctx<Msg>) {
        let (Some(path), Some(favs)) = (self.file.clone(), self.favorites.clone()) else {
            return;
        };
        let version = self.latest_save.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = self.latest_save.clone();
        ctx.spawn(format!("save-{version}"), move |_t: &CancelToken| {
            if latest.load(Ordering::SeqCst) != version {
                return None;
            }
            Some(Msg::Saved(favorites::write(&path, &favs)))
        });
    }

    /// Como `AllAppsSearchBarController.reset`: sin búsqueda, sin foco, sin
    /// teclado y arriba del todo.
    fn reset(&mut self, ctx: &mut Ctx<Msg>) {
        if !self.query.is_empty() {
            self.query.clear();
            self.rebuild();
        }
        ctx.scroll_to_item(LIST, 0, 0);
        ctx.call(platform::CLEAR_FOCUS, Vec::new(), |_| Some(Msg::Done));
    }

    fn open(&self, id: &AppId, ctx: &mut Ctx<Msg>) {
        let Some(app) = self.find(id) else {
            return;
        };
        if !app.enabled {
            return;
        }
        ctx.call(action::START, app.target_args(), |r| {
            Some(Msg::Opened(matches!(r, CallResult::Ok(b) if b == [0])))
        });
    }
}

/// FNV-1a de 64 bits: clave estable de una actividad en una sección.
fn fnv(section: u8, a: &AppEntry) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: u8| {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    eat(section);
    for b in a.package.bytes() {
        eat(b);
    }
    eat(b'/');
    for b in a.class.bytes() {
        eat(b);
    }
    eat(b'#');
    for b in a.serial.to_le_bytes() {
        eat(b);
    }
    h
}

/// Claves únicas de las filas: fijas para cabeceras y pie, y la huella de
/// cada actividad por sección. Una colisión (improbable) se resuelve con la
/// siguiente libre, siempre igual para la misma lista.
fn row_keys(rows: &[Row], apps: &[AppEntry]) -> Vec<u64> {
    let mut used = std::collections::HashSet::with_capacity(rows.len());
    rows.iter()
        .map(|r| {
            let mut k = match r {
                Row::FavoritesHeader => KEY_FAVORITES_HEADER,
                Row::AllHeader => KEY_ALL_HEADER,
                Row::NoResults => KEY_NO_RESULTS,
                Row::Footer => KEY_FOOTER,
                Row::Favorite(i) => fnv(1, &apps[*i]),
                Row::App(i) => fnv(2, &apps[*i]),
                Row::Result(i) => fnv(3, &apps[*i]),
            };
            if matches!(r, Row::Favorite(_) | Row::App(_) | Row::Result(_)) {
                while k <= KEY_FOOTER || used.contains(&k) {
                    k = k.wrapping_add(0x9e37_79b9_7f4a_7c15);
                }
            }
            used.insert(k);
            k
        })
        .collect()
}

impl App for Launcher {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, ctx: &mut Ctx<Msg>) -> Self {
        let query = match saved {
            Some([SAVE_VERSION, rest @ ..]) => String::from_utf8(rest.to_vec()).unwrap_or_default(),
            _ => String::new(),
        };
        let file = ctx
            .env()
            .files_dir
            .as_ref()
            .map(|d| d.join(favorites::FILE_NAME));
        let mut app = Launcher {
            order: Order::new(&ctx.env().locale),
            apps: None,
            favorites: None,
            query,
            rows: Rc::from([]),
            keys: Rc::from([]),
            file: file.clone(),
            latest_save: Arc::new(AtomicU64::new(0)),
            save_failed: false,
        };
        match file {
            Some(path) => ctx.spawn("load", move |_t: &CancelToken| {
                Some(Msg::FavoritesLoaded(favorites::read(&path)))
            }),
            None => app.favorites = Some(Vec::new()),
        }
        app
    }

    fn update(&mut self, msg: Msg, ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Apps(PlatformEvent::Data(b)) => {
                // Una instantánea ilegible no cambia lo mostrado.
                if let Some(c) = apps::decode(&b) {
                    self.apps = Some(self.order.sort(c.apps).into());
                    self.rebuild();
                }
            }
            // La lista sigue siendo la última conocida: abrir una app que ya
            // no existe lo avisa el anfitrión.
            Msg::Apps(PlatformEvent::Lost) => {}
            Msg::FavoritesLoaded(favs) => {
                if self.favorites.is_none() {
                    self.favorites = Some(favs);
                    self.rebuild();
                }
            }
            Msg::Saved(ok) => self.save_failed = !ok,
            Msg::Query(q) => {
                if q != self.query {
                    self.query = q;
                    self.rebuild();
                }
            }
            Msg::Submit => {
                if let Some(first) = self.results().first() {
                    let id = self.apps()[*first].id();
                    self.open(&id, ctx);
                }
            }
            Msg::Open(id) => self.open(&id, ctx),
            Msg::Opened(ok) => {
                if !ok {
                    ctx.call(
                        platform::TOAST,
                        platform::toast(strings::NOT_INSTALLED, false),
                        |_| Some(Msg::Done),
                    );
                }
            }
            Msg::ToggleFavorite(id) => {
                let Some(favs) = self.favorites.as_mut() else {
                    return;
                };
                match favs.iter().position(|f| *f == id) {
                    Some(at) => {
                        favs.remove(at);
                    }
                    None => favs.push(id),
                }
                self.rebuild();
                self.save_favorites(ctx);
            }
            Msg::ClearSearch => self.reset(ctx),
            Msg::NewIntent(Some(i)) if i.home => self.reset(ctx),
            Msg::NewIntent(_) => {}
            Msg::HomeSettings => ctx.call(action::HOME_SETTINGS, Vec::new(), |_| Some(Msg::Done)),
            Msg::Done => {}
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.column("screen", |ui| {
            ui.text_field("search", self.query.clone(), Msg::Query)
                .placeholder(strings::SEARCH_HINT)
                .keyboard(KeyboardOptions {
                    capitalization: Capitalization::Words,
                    auto_correct: false,
                    keyboard_type: KeyboardType::Text,
                    ime_action: ImeAction::Search,
                    single_line: true,
                })
                .max_lines(1)
                .on_ime_action(Msg::Submit)
                .test_tag("search")
                .modifier(Modifier::new().fill_max_width().padding_xy(16.0, 8.0));
            if !self.ready() {
                return;
            }
            let rows = self.rows.clone();
            let apps = self.apps.clone().unwrap_or_else(|| Rc::from([]));
            let favs = self.favorites().to_vec();
            let query = self.query.clone();
            ui.lazy_column(LIST, self.keys.clone(), move |ui, i| match &rows[i] {
                Row::FavoritesHeader => header(ui, "favorites-header", strings::FAVORITES),
                Row::AllHeader => header(ui, "all-header", strings::ALL_APPS),
                Row::Favorite(a) => app_row(ui, &apps[*a], true, "fav-"),
                Row::App(a) | Row::Result(a) => {
                    let id = apps[*a].id();
                    app_row(ui, &apps[*a], favs.contains(&id), "app-")
                }
                Row::NoResults => {
                    ui.text("no-results", strings::no_results(&query))
                        .style(TextStyle::Body)
                        .color_role(ColorRole::OnSurfaceVariant)
                        .test_tag("no-results")
                        .modifier(Modifier::new().fill_max_width().padding(16.0));
                }
                Row::Footer => {
                    ui.button("choose", strings::CHOOSE_LAUNCHER, Msg::HomeSettings)
                        .text_button()
                        .test_tag("choose-launcher")
                        .modifier(Modifier::new().padding_xy(8.0, 8.0));
                }
            })
            .modifier(Modifier::new().fill_max_width().weight(1.0))
            .test_tag("apps");
        })
        .modifier(Modifier::new().fill_max_size());
    }

    fn save(&self) -> Option<Vec<u8>> {
        let mut v = Vec::with_capacity(1 + self.query.len());
        v.push(SAVE_VERSION);
        v.extend_from_slice(self.query.as_bytes());
        Some(v)
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        vec![
            Subscription::platform("apps", apps::SOURCE, Vec::new(), |ev| Some(Msg::Apps(ev))),
            Subscription::platform("intents", platform::NEW_INTENT, Vec::new(), |ev| {
                Some(Msg::NewIntent(match ev {
                    PlatformEvent::Data(b) => NewIntent::decode(&b),
                    PlatformEvent::Lost => None,
                }))
            }),
        ]
    }

    fn back(&self) -> Option<Msg> {
        (!self.query.is_empty()).then_some(Msg::ClearSearch)
    }
}

fn header(ui: &mut Ui<Msg>, tag: &'static str, text: &str) {
    ui.text(tag, text)
        .style(TextStyle::TitleMedium)
        .color_role(ColorRole::Primary)
        .heading()
        .test_tag(tag)
        .modifier(
            Modifier::new()
                .fill_max_width()
                .padding_each(16.0, 16.0, 16.0, 8.0),
        );
}

/// Fila de una app: icono de 48 dp y etiqueta en una línea. La fila exterior
/// lleva toque y pulsación larga en todo su ancho (`combinedClickable` antes
/// de `padding` en Compose); la interior, el relleno.
fn app_row(ui: &mut Ui<Msg>, app: &AppEntry, favorite: bool, tag_prefix: &str) {
    let id = app.id();
    let row = ui
        .row("row", |ui| {
            ui.row("content", |ui| {
                ui.image("icon", app.icon_key())
                    .modifier(Modifier::new().size(48.0, 48.0));
                ui.text("label", app.label.clone())
                    .style(TextStyle::Body)
                    .max_lines(1)
                    .modifier(
                        Modifier::new()
                            .weight(1.0)
                            .padding_each(16.0, 0.0, 0.0, 0.0),
                    );
            })
            .modifier(Modifier::new().fill_max_size().padding_xy(16.0, 0.0))
            .vertical(Vertical::CenterVertically);
        })
        .modifier(Modifier::new().fill_max_width().height(64.0))
        .enabled(app.enabled)
        .on_click(Msg::Open(id.clone()))
        .on_long_click(Msg::ToggleFavorite(id))
        .long_click_label(if favorite {
            strings::REMOVE_FAVORITE
        } else {
            strings::ADD_FAVORITE
        })
        .test_tag(format!(
            "{tag_prefix}{}/{}#{}",
            app.package, app.class, app.serial
        ));
    // Apps de otro perfil o en pausa: «… de trabajo», «Se inhabilitó …».
    if let Some(d) = app.description() {
        row.description(d);
    }
}

unbound_ui_android::export_app!(Launcher);
