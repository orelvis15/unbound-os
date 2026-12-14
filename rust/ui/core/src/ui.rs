//! Declaración de pantallas: `view` construye un árbol ligero de elementos a
//! partir del estado, sin E/S ni efectos (§21 de la Parte II). El motor lo
//! compara con el árbol retenido y emite solo los cambios.
//!
//! ```
//! use unbound_ui::{Modifier, Ui};
//! #[derive(Clone)]
//! enum Msg { Add }
//! fn view(n: u32, ui: &mut Ui<Msg>) {
//!     ui.column("main", |ui| {
//!         ui.text("count", format!("Contador · {n}"));
//!         ui.button("add", "Sumar", Msg::Add);
//!     })
//!     .modifier(Modifier::new().padding(16.0));
//! }
//! ```

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use crate::props::{
    Alignment, Arrangement, Color, ContainerParams, Dp, Horizontal, Kind, LazyParams, Modifier,
    Props, TextStyle, Vertical,
};

/// Clave de un elemento, única entre sus hermanos. Debe ser estable: nunca un
/// índice de una lista que puede reordenarse, ni un texto traducido.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Str(Cow<'static, str>),
    Int(u64),
}

impl From<&'static str> for Key {
    fn from(s: &'static str) -> Key {
        Key::Str(Cow::Borrowed(s))
    }
}

impl From<String> for Key {
    fn from(s: String) -> Key {
        Key::Str(Cow::Owned(s))
    }
}

impl From<u64> for Key {
    fn from(v: u64) -> Key {
        Key::Int(v)
    }
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Key::Str(s) => write!(f, "{s}"),
            Key::Int(v) => write!(f, "#{v}"),
        }
    }
}

/// Manejadores de eventos de un elemento.
pub(crate) struct Handlers<M> {
    pub(crate) on_click: Option<M>,
    pub(crate) on_toggle: Option<Rc<dyn Fn(bool) -> M>>,
    /// Texto nuevo escrito en un campo.
    pub(crate) on_text: Option<Rc<dyn Fn(String) -> M>>,
    /// Tecla de acción del teclado en un campo.
    pub(crate) on_ime_action: Option<M>,
    /// Petición de cerrar un diálogo (atrás o toque fuera).
    pub(crate) on_dismiss: Option<M>,
    /// Pulsación larga.
    pub(crate) on_long_click: Option<M>,
}

impl<M> Default for Handlers<M> {
    fn default() -> Self {
        Handlers {
            on_click: None,
            on_toggle: None,
            on_text: None,
            on_ime_action: None,
            on_dismiss: None,
            on_long_click: None,
        }
    }
}

/// Nodo del árbol declarado en una composición.
pub(crate) struct Element<M> {
    pub(crate) key: Key,
    pub(crate) kind: Kind,
    pub(crate) props: Props,
    pub(crate) modifier: Modifier,
    pub(crate) params: ContainerParams,
    pub(crate) handlers: Handlers<M>,
    pub(crate) children: Vec<Element<M>>,
}

impl<M> Element<M> {
    fn new(key: Key, kind: Kind) -> Self {
        Element {
            key,
            kind,
            props: Props::default(),
            modifier: Modifier::default(),
            params: ContainerParams::default(),
            handlers: Handlers::default(),
            children: Vec::new(),
        }
    }
}

/// Ventanas de composición de las listas perezosas: qué índices compone cada
/// lista (por su clave) en esta composición. Las fija la medida.
pub(crate) type LazyWindows = Rc<std::cell::RefCell<HashMap<Key, Range<usize>>>>;

/// Constructor de un nivel del árbol.
pub struct Ui<M> {
    pub(crate) children: Vec<Element<M>>,
    pub(crate) lazy: LazyWindows,
}

impl<M: Clone + 'static> Default for Ui<M> {
    fn default() -> Self {
        Ui::new()
    }
}

impl<M: Clone + 'static> Ui<M> {
    pub fn new() -> Ui<M> {
        Ui::with_windows(LazyWindows::default())
    }

    pub(crate) fn with_windows(lazy: LazyWindows) -> Ui<M> {
        Ui {
            children: Vec::new(),
            lazy,
        }
    }

    fn nested(&self) -> Ui<M> {
        Ui::with_windows(self.lazy.clone())
    }

    fn push(&mut self, el: Element<M>) -> NodeBuilder<'_, M> {
        self.children.push(el);
        NodeBuilder {
            el: self.children.last_mut().expect("recién añadido"),
        }
    }

    fn container(
        &mut self,
        key: Key,
        kind: Kind,
        content: impl FnOnce(&mut Ui<M>),
    ) -> NodeBuilder<'_, M> {
        let mut inner = self.nested();
        content(&mut inner);
        let mut el = Element::new(key, kind);
        el.children = inner.children;
        self.push(el)
    }

    /// Columna (`Column` de Compose).
    pub fn column(
        &mut self,
        key: impl Into<Key>,
        content: impl FnOnce(&mut Ui<M>),
    ) -> NodeBuilder<'_, M> {
        self.container(key.into(), Kind::Column, content)
    }

    /// Fila (`Row` de Compose).
    pub fn row(
        &mut self,
        key: impl Into<Key>,
        content: impl FnOnce(&mut Ui<M>),
    ) -> NodeBuilder<'_, M> {
        self.container(key.into(), Kind::Row, content)
    }

    /// Caja con hijos superpuestos (`Box` de Compose).
    pub fn boxed(
        &mut self,
        key: impl Into<Key>,
        content: impl FnOnce(&mut Ui<M>),
    ) -> NodeBuilder<'_, M> {
        self.container(key.into(), Kind::Box, content)
    }

    /// Columna con desplazamiento vertical (`Column` + `verticalScroll`).
    pub fn vertical_scroll(
        &mut self,
        key: impl Into<Key>,
        content: impl FnOnce(&mut Ui<M>),
    ) -> NodeBuilder<'_, M> {
        self.container(key.into(), Kind::VerticalScroll, content)
    }

    /// Lista perezosa vertical, como `LazyColumn { items(n, key = …) { … } }`.
    ///
    /// `keys` da la clave de cada elemento, en orden: estable y única (por
    /// ejemplo el id del par), nunca la posición. Solo se llama a `item` para
    /// los índices que pide la medida (los visibles y poco más); cada elemento
    /// debe declarar un nodo raíz, que toma la clave del elemento. Si declara
    /// varios, se envuelven en una caja, que los superpone como Compose.
    ///
    /// La clave de la lista identifica su posición de desplazamiento, que se
    /// guarda con la ventana: debe ser única entre las listas de la app.
    pub fn lazy_column(
        &mut self,
        key: impl Into<Key>,
        keys: Rc<[u64]>,
        mut item: impl FnMut(&mut Ui<M>, usize),
    ) -> NodeBuilder<'_, M> {
        let key = key.into();
        let window = self.lazy.borrow().get(&key).cloned().unwrap_or(0..0);
        let start = window.start.min(keys.len());
        let end = window.end.clamp(start, keys.len());
        let mut el = Element::new(key, Kind::LazyColumn);
        el.children.reserve(end - start);
        for index in start..end {
            let mut inner = self.nested();
            item(&mut inner, index);
            let item_key = Key::Int(keys[index]);
            let mut root = if inner.children.len() == 1 {
                inner.children.pop().expect("un hijo")
            } else {
                let mut wrapper = Element::new(item_key.clone(), Kind::Box);
                wrapper.children = inner.children;
                wrapper
            };
            root.key = item_key;
            el.children.push(root);
        }
        el.params.lazy = Some(LazyParams {
            keys,
            first: start,
            content_padding: [Dp(0.0); 4],
        });
        self.push(el)
    }

    pub fn text(&mut self, key: impl Into<Key>, text: impl Into<String>) -> NodeBuilder<'_, M> {
        let mut el = Element::new(key.into(), Kind::Text);
        el.props.text = text.into();
        self.push(el)
    }

    pub fn button(
        &mut self,
        key: impl Into<Key>,
        label: impl Into<String>,
        on_click: M,
    ) -> NodeBuilder<'_, M> {
        let mut el = Element::new(key.into(), Kind::Button);
        el.props.text = label.into();
        el.props.clickable = true;
        el.handlers.on_click = Some(on_click);
        self.push(el)
    }

    /// Interruptor con etiqueta. `on_change` recibe el valor pedido; el estado
    /// mostrado sigue siendo `checked` hasta que la app lo cambie.
    pub fn switch(
        &mut self,
        key: impl Into<Key>,
        label: impl Into<String>,
        checked: bool,
        on_change: impl Fn(bool) -> M + 'static,
    ) -> NodeBuilder<'_, M> {
        let mut el = Element::new(key.into(), Kind::Switch);
        el.props.text = label.into();
        el.props.checked = checked;
        el.props.clickable = true;
        el.handlers.on_toggle = Some(Rc::new(on_change));
        self.push(el)
    }

    /// Campo de texto controlado, como `BasicTextField(value: String,
    /// onValueChange)` con el aspecto de `OutlinedTextField`: muestra `value`
    /// y cada cambio del texto que escribe la persona (no los de solo
    /// selección o composición) envía `on_change` con el texto nuevo. Lo
    /// mostrado sigue siendo `value` hasta que la app lo cambie; si la app
    /// pone otro texto, el teclado empieza de nuevo sobre él.
    pub fn text_field(
        &mut self,
        key: impl Into<Key>,
        value: impl Into<String>,
        on_change: impl Fn(String) -> M + 'static,
    ) -> NodeBuilder<'_, M> {
        let mut el = Element::new(key.into(), Kind::TextField);
        el.props.text = value.into();
        el.handlers.on_text = Some(Rc::new(on_change));
        self.push(el)
    }

    /// Opción de selección única con etiqueta (como una fila
    /// `Modifier.selectable(role = Role.RadioButton)` con `RadioButton` y
    /// texto). Pulsarla envía `on_click`; lo mostrado sigue siendo `selected`
    /// hasta que la app lo cambie.
    pub fn radio(
        &mut self,
        key: impl Into<Key>,
        label: impl Into<String>,
        selected: bool,
        on_click: M,
    ) -> NodeBuilder<'_, M> {
        let mut el = Element::new(key.into(), Kind::Radio);
        el.props.text = label.into();
        el.props.checked = selected;
        el.props.clickable = true;
        el.handlers.on_click = Some(on_click);
        self.push(el)
    }

    /// Diálogo en su propia ventana, como `Dialog(onDismissRequest)` de
    /// Compose con `DialogProperties()` por defecto: atrás y un toque fuera
    /// del contenido piden cerrarlo con `on_dismiss`, pero solo se cierra
    /// cuando la app deja de declararlo. El contenido se mide y coloca aparte
    /// (como `DialogLayout`: el mayor de los hijos, arriba a la izquierda) y no
    /// ocupa sitio en el padre.
    pub fn dialog(
        &mut self,
        key: impl Into<Key>,
        on_dismiss: M,
        content: impl FnOnce(&mut Ui<M>),
    ) -> NodeBuilder<'_, M> {
        let mut inner = self.nested();
        content(&mut inner);
        let mut el = Element::new(key.into(), Kind::Dialog);
        el.children = inner.children;
        el.handlers.on_dismiss = Some(on_dismiss);
        self.push(el)
    }

    /// Fila de botones de `AlertDialog` (solo para [`Ui::alert_dialog`]).
    pub(crate) fn dialog_buttons(
        &mut self,
        key: impl Into<Key>,
        content: impl FnOnce(&mut Ui<M>),
    ) -> NodeBuilder<'_, M> {
        self.container(key.into(), Kind::DialogButtons, content)
    }

    pub fn spacer(&mut self, key: impl Into<Key>) -> NodeBuilder<'_, M> {
        self.push(Element::new(key.into(), Kind::Spacer))
    }

    /// Imagen que resuelve el anfitrión, como `Image(painter, contentDescription,
    /// contentScale = ContentScale.Fit)`. `source` es una clave
    /// `esquema:resto` (p. ej. el icono de una actividad); la imagen se carga
    /// fuera del hilo de interfaz y, mientras tanto, el hueco queda vacío.
    /// Se mide como `Modifier.paint(sizeToIntrinsics = true)`: con tamaño fijo,
    /// ese tamaño; si no, el propio de la imagen ajustado a las cotas. Sin
    /// [`NodeBuilder::description`] es decorativa y no se anuncia
    /// (`contentDescription = null`).
    pub fn image(&mut self, key: impl Into<Key>, source: impl Into<String>) -> NodeBuilder<'_, M> {
        let mut el = Element::new(key.into(), Kind::Image);
        el.props.image = Some(source.into());
        self.push(el)
    }
}

/// Ajustes del último elemento añadido.
pub struct NodeBuilder<'a, M> {
    el: &'a mut Element<M>,
}

impl<M> NodeBuilder<'_, M> {
    pub fn modifier(self, m: Modifier) -> Self {
        self.el.modifier = m;
        self
    }

    pub fn arrangement(self, a: Arrangement) -> Self {
        self.el.params.arrangement = a;
        self
    }

    /// Alineación horizontal de los hijos de una columna.
    pub fn horizontal(self, a: Horizontal) -> Self {
        self.el.params.horizontal = a;
        self
    }

    /// Alineación vertical de los hijos de una fila.
    pub fn vertical(self, a: Vertical) -> Self {
        self.el.params.vertical = a;
        self
    }

    /// `contentPadding` de una lista perezosa (inicio, arriba, fin, abajo).
    pub fn content_padding(self, start: f32, top: f32, end: f32, bottom: f32) -> Self {
        if let Some(l) = self.el.params.lazy.as_mut() {
            l.content_padding = [Dp(start), Dp(top), Dp(end), Dp(bottom)];
        }
        self
    }

    /// Color del texto, fijo o un rol del tema (`ColorRole`).
    pub fn color_role(self, r: crate::props::ColorRole) -> Self {
        self.el.props.color = Some(Color::Role(r));
        self
    }

    /// Fondo con un rol del tema (`ColorRole`).
    pub fn background_role(self, r: crate::props::ColorRole) -> Self {
        self.el.props.background = Some(Color::Role(r));
        self
    }

    pub fn content_alignment(self, a: Alignment) -> Self {
        self.el.params.content_alignment = a;
        self
    }

    pub fn style(self, s: TextStyle) -> Self {
        self.el.props.style = s;
        self
    }

    pub fn color(self, c: Color) -> Self {
        self.el.props.color = Some(c);
        self
    }

    pub fn background(self, c: Color) -> Self {
        self.el.props.background = Some(c);
        self
    }

    pub fn corner_radius(self, r: f32) -> Self {
        self.el.props.corner_radius = Dp(r);
        self
    }

    /// Texto de ayuda que muestra un campo vacío (`placeholder`).
    pub fn placeholder(self, text: impl Into<String>) -> Self {
        self.el.props.hint = Some(text.into());
        self
    }

    /// Teclado de un campo (`keyboardOptions` y `singleLine`).
    pub fn keyboard(self, options: crate::props::KeyboardOptions) -> Self {
        self.el.props.keyboard = options;
        self
    }

    /// Mensaje al pulsar la tecla de acción del teclado (`keyboardActions`).
    pub fn on_ime_action(self, msg: M) -> Self {
        self.el.handlers.on_ime_action = Some(msg);
        self.el.props.ime_handler = true;
        self
    }

    pub fn max_lines(self, n: u16) -> Self {
        self.el.props.max_lines = n;
        self
    }

    pub fn enabled(self, on: bool) -> Self {
        self.el.props.enabled = on;
        self
    }

    pub fn description(self, d: impl Into<String>) -> Self {
        self.el.props.description = Some(d.into());
        self
    }

    pub fn heading(self) -> Self {
        self.el.props.heading = true;
        self
    }

    pub fn live_region(self) -> Self {
        self.el.props.live_region = true;
        self
    }

    pub fn test_tag(self, t: impl Into<String>) -> Self {
        self.el.props.test_tag = Some(t.into());
        self
    }

    /// Botón de texto de Material 3 (`TextButton`) en lugar de `Button`.
    pub fn text_button(self) -> Self {
        self.el.props.button_style = crate::props::ButtonStyle::Text;
        self
    }

    /// Título de panel para TalkBack (`Modifier.semantics { paneTitle = … }`).
    pub fn pane_title(self, title: crate::props::PaneTitle) -> Self {
        self.el.props.pane_title = Some(title);
        self
    }

    /// `Box(propagateMinConstraints = true)`: el hijo recibe también las
    /// cotas mínimas de la caja.
    pub fn propagate_min_constraints(self) -> Self {
        self.el.params.propagate_min_constraints = true;
        self
    }

    /// Las opciones hijas forman un grupo de selección única
    /// (`Modifier.selectableGroup()` de Compose).
    pub fn selectable_group(self) -> Self {
        self.el.props.selectable_group = true;
        self
    }

    /// Hace pulsable cualquier nodo (por ejemplo una fila de lista).
    pub fn on_click(self, msg: M) -> Self {
        self.el.props.clickable = true;
        self.el.handlers.on_click = Some(msg);
        self
    }

    /// Pulsación larga, como `combinedClickable(onLongClick = …)`: el
    /// anfitrión la reconoce tras `ViewConfiguration.getLongPressTimeout()`,
    /// con respuesta háptica, y la ofrece a accesibilidad como
    /// `ACTION_LONG_CLICK`.
    pub fn on_long_click(self, msg: M) -> Self {
        self.el.props.long_clickable = true;
        self.el.handlers.on_long_click = Some(msg);
        self
    }

    /// Nombre de la acción de pulsación larga para accesibilidad
    /// (`onLongClickLabel`): TalkBack dice «Toca dos veces y mantén pulsado
    /// para …».
    pub fn long_click_label(self, label: impl Into<String>) -> Self {
        self.el.props.long_click_label = Some(label.into());
        self
    }

    /// Fuente monoespaciada (`fontFamily = FontFamily.Monospace`), con el
    /// tamaño y el peso del estilo: para huellas y claves que se comparan
    /// cifra a cifra.
    pub fn monospace(self) -> Self {
        self.el.props.monospace = true;
        self
    }
}
