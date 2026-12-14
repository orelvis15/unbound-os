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
use std::rc::Rc;

use crate::props::{
    Alignment, Arrangement, Color, ContainerParams, Dp, Horizontal, Kind, Modifier, Props,
    TextStyle, Vertical,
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
}

impl<M> Default for Handlers<M> {
    fn default() -> Self {
        Handlers {
            on_click: None,
            on_toggle: None,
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

/// Constructor de un nivel del árbol.
pub struct Ui<M> {
    pub(crate) children: Vec<Element<M>>,
}

impl<M: Clone + 'static> Default for Ui<M> {
    fn default() -> Self {
        Ui::new()
    }
}

impl<M: Clone + 'static> Ui<M> {
    pub fn new() -> Ui<M> {
        Ui {
            children: Vec::new(),
        }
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
        let mut inner = Ui::new();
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

    pub fn spacer(&mut self, key: impl Into<Key>) -> NodeBuilder<'_, M> {
        self.push(Element::new(key.into(), Kind::Spacer))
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
}
