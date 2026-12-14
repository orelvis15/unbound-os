//! Árbol retenido y reconciliación (§21.2 de la Parte II).
//!
//! 1. Las claves son únicas entre hermanos; la identidad de un nodo es su
//!    clave más la cadena de padres.
//! 2. Misma clave y misma clase: se conserva el nodo y se emiten solo las
//!    propiedades que cambian. Misma clave y otra clase: baja y alta.
//! 3. Una clave repetida invalida toda la composición antes de tocar el árbol
//!    publicado (rechazo atómico).
//! 4. Los nodos dados de baja liberan su hueco con otra generación: un evento
//!    pendiente dirigido al nodo viejo no llega al nuevo.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::id::{Arena, NodeId};
use crate::patch::Patch;
use crate::props::{ContainerParams, Kind, Modifier, Props};
use crate::ui::{Element, Handlers, Key};

/// Nodo publicado.
pub(crate) struct Node<M> {
    pub(crate) key: Key,
    pub(crate) kind: Kind,
    pub(crate) props: Props,
    pub(crate) modifier: Modifier,
    pub(crate) params: ContainerParams,
    pub(crate) handlers: Handlers<M>,
    pub(crate) parent: NodeId,
    pub(crate) children: Vec<NodeId>,
    /// Versión del árbol en la que cambió por última vez algo que afecta a la
    /// medida dentro de este subárbol (el nodo, sus hijos o su orden).
    pub(crate) measure_stamp: u64,
}

/// Composición rechazada; el árbol publicado no cambia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposeError {
    /// Dos hermanos con la misma clave. `path` es la ruta de claves del padre.
    DuplicateKey { path: String, key: String },
}

impl std::fmt::Display for ComposeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ComposeError::DuplicateKey { path, key } => {
                write!(f, "clave repetida «{key}» en «{path}»")
            }
        }
    }
}

impl std::error::Error for ComposeError {}

/// Clase de evento que llega del anfitrión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    Click,
    Toggle(bool),
    /// Texto nuevo de un campo, escrito por la persona.
    TextChanged(String),
    /// Tecla de acción del teclado en un campo.
    ImeAction,
    /// Petición de cerrar un diálogo: atrás o un toque fuera de su contenido.
    DismissRequest,
    /// Pulsación larga (táctil o `ACTION_LONG_CLICK` de accesibilidad).
    LongClick,
    /// Gesto o botón «atrás» de la ventana. No va a un nodo: lo atiende
    /// [`crate::App::back`] mientras devuelva un mensaje (`BackHandler`).
    Back,
}

pub struct Tree<M> {
    pub(crate) arena: Arena<Node<M>>,
    version: u64,
    /// Versión que tendrá el árbol si la reconciliación en curso cambia algo.
    next_stamp: u64,
}

impl<M: Clone + 'static> Default for Tree<M> {
    fn default() -> Self {
        Tree::new()
    }
}

impl<M: Clone + 'static> Tree<M> {
    pub fn new() -> Tree<M> {
        let mut arena = Arena::new();
        let root = arena.insert(Node {
            key: Key::from("root"),
            kind: Kind::Box,
            props: Props::default(),
            modifier: Modifier::new().fill_max_size(),
            params: ContainerParams::default(),
            handlers: Handlers::default(),
            parent: NodeId::ROOT,
            children: Vec::new(),
            measure_stamp: 0,
        });
        debug_assert_eq!(root, NodeId::ROOT);
        Tree {
            arena,
            version: 0,
            next_stamp: 0,
        }
    }

    /// Versión del último lote publicado.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Nodos vivos, incluida la raíz.
    pub fn len(&self) -> usize {
        self.arena.len()
    }

    pub fn is_empty(&self) -> bool {
        self.arena.len() <= 1
    }

    /// Huecos reservados en la arena, vivos y libres. Crece solo con el
    /// máximo de nodos vivos a la vez: los retirados se reutilizan (R-02).
    pub fn slot_count(&self) -> usize {
        self.arena.slot_count()
    }

    /// Compone `view` y la reconcilia con el árbol publicado.
    pub fn compose(
        &mut self,
        view: impl FnOnce(&mut crate::ui::Ui<M>),
    ) -> Result<Vec<Patch>, ComposeError> {
        let mut ui = crate::ui::Ui::new();
        view(&mut ui);
        self.reconcile(ui.children)
    }

    /// Reconcilia la composición nueva con el árbol publicado y devuelve los
    /// parches (vacío si nada cambió). La versión solo avanza si hay cambios.
    pub(crate) fn reconcile(&mut self, roots: Vec<Element<M>>) -> Result<Vec<Patch>, ComposeError> {
        validate(&roots, "root")?;
        let mut out = Vec::new();
        let mut layout = false;
        self.next_stamp = self.version + 1;
        self.reconcile_children(NodeId::ROOT, roots, &mut out, &mut layout);
        if layout {
            out.push(Patch::Layout);
        }
        if !out.is_empty() {
            self.version += 1;
        }
        Ok(out)
    }

    fn reconcile_children(
        &mut self,
        parent: NodeId,
        elements: Vec<Element<M>>,
        out: &mut Vec<Patch>,
        layout: &mut bool,
    ) {
        let old: Vec<NodeId> = self.arena.get(parent).expect("padre vivo").children.clone();
        let mut by_key: HashMap<Key, NodeId> = HashMap::with_capacity(old.len());
        for id in &old {
            let key = self.arena.get(*id).expect("hijo vivo").key.clone();
            by_key.insert(key, *id);
        }
        let mut next = Vec::with_capacity(elements.len());
        for el in elements {
            match by_key.remove(&el.key) {
                Some(id) if self.arena.get(id).expect("vivo").kind == el.kind => {
                    self.update(id, el, out, layout);
                    next.push(id);
                }
                Some(id) => {
                    self.remove_subtree(id, out);
                    next.push(self.create(parent, el, out));
                }
                None => next.push(self.create(parent, el, out)),
            }
        }
        // Bajas de lo que ya no está, en el orden anterior (determinista).
        let leftover: HashSet<NodeId> = by_key.into_values().collect();
        for id in &old {
            if leftover.contains(id) {
                self.remove_subtree(*id, out);
            }
        }
        if next != old {
            *layout = true;
            self.mark(parent);
            out.push(Patch::Order {
                parent,
                children: next.clone(),
            });
            self.arena.get_mut(parent).expect("padre vivo").children = next;
        }
    }

    fn create(&mut self, parent: NodeId, el: Element<M>, out: &mut Vec<Patch>) -> NodeId {
        let Element {
            key,
            kind,
            props,
            modifier,
            params,
            handlers,
            children,
        } = el;
        let all = props.all();
        let id = self.arena.insert(Node {
            key,
            kind,
            props,
            modifier,
            params,
            handlers,
            parent,
            children: Vec::new(),
            measure_stamp: self.next_stamp,
        });
        out.push(Patch::Create {
            id,
            parent,
            kind,
            props: all,
        });
        if !children.is_empty() {
            let mut ignored = false;
            self.reconcile_children(id, children, out, &mut ignored);
        }
        id
    }

    fn update(&mut self, id: NodeId, el: Element<M>, out: &mut Vec<Patch>, layout: &mut bool) {
        let Element {
            props,
            modifier,
            params,
            handlers,
            children,
            ..
        } = el;
        let node = self.arena.get_mut(id).expect("vivo");
        let delta = props.diff(&node.props);
        let mut measure = false;
        if !delta.is_empty() {
            // Texto, estilo y líneas cambian la medida de la hoja.
            if delta.iter().any(|p| {
                matches!(
                    p,
                    crate::props::Prop::Text(_)
                        | crate::props::Prop::Style(_)
                        | crate::props::Prop::MaxLines(_)
                        | crate::props::Prop::Hint(_)
                        | crate::props::Prop::Keyboard(_)
                        | crate::props::Prop::ImeHandler(_)
                )
            }) {
                *layout = true;
                measure = true;
            }
            out.push(Patch::Update { id, props: delta });
            node.props = props;
        }
        if node.modifier != modifier || node.params != params {
            *layout = true;
            measure = true;
            node.modifier = modifier;
            node.params = params;
        }
        // Los manejadores se sustituyen siempre: un toque usa la acción vigente.
        node.handlers = handlers;
        if measure {
            self.mark(id);
        }
        self.reconcile_children(id, children, out, layout);
    }

    /// Sella `id` y sus antecesores con la versión que está componiéndose:
    /// algo de su subárbol cambia la medida (en Compose, una petición de
    /// medida que sube hasta el padre que mide al hijo).
    fn mark(&mut self, id: NodeId) {
        let stamp = self.next_stamp;
        let mut cur = id;
        while let Some(n) = self.arena.get_mut(cur) {
            if n.measure_stamp == stamp {
                break;
            }
            n.measure_stamp = stamp;
            if cur == NodeId::ROOT {
                break;
            }
            cur = n.parent;
        }
    }

    /// Versión del último cambio que afecta a la medida dentro del subárbol
    /// de `id` (el propio nodo incluido).
    pub fn measure_stamp(&self, id: NodeId) -> Option<u64> {
        self.arena.get(id).map(|n| n.measure_stamp)
    }

    fn remove_subtree(&mut self, id: NodeId, out: &mut Vec<Patch>) {
        out.push(Patch::Remove { id });
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            if let Some(node) = self.arena.remove(n) {
                stack.extend(node.children);
            }
        }
    }

    /// Mensaje del manejador vigente para un evento, si el nodo sigue vivo
    /// (misma generación), habilitado y con manejador de esa clase.
    pub fn handler(&self, target: NodeId, kind: &EventKind) -> Option<M> {
        if target == NodeId::ROOT {
            return None;
        }
        let node = self.arena.get(target)?;
        // Como `onDismissRequest`: no depende de que algo esté habilitado.
        if let EventKind::DismissRequest = kind {
            return node.handlers.on_dismiss.clone();
        }
        if !node.props.enabled || !self.ancestors_enabled(node.parent) {
            return None;
        }
        match kind {
            // Un campo recibe texto y acciones sin ser pulsable.
            EventKind::TextChanged(text) => {
                return node.handlers.on_text.as_ref().map(|f| f(text.clone()));
            }
            EventKind::ImeAction => return node.handlers.on_ime_action.clone(),
            // `combinedClickable` sin `onClick` útil sigue aceptando la larga.
            EventKind::LongClick if node.props.long_clickable => {
                return node.handlers.on_long_click.clone();
            }
            EventKind::LongClick | EventKind::Back => return None,
            _ if !node.props.clickable => return None,
            _ => {}
        }
        match kind {
            EventKind::Click => node.handlers.on_click.clone().or_else(|| {
                // Un toque sobre un interruptor equivale a pedir el valor contrario.
                node.handlers
                    .on_toggle
                    .as_ref()
                    .map(|f| f(!node.props.checked))
            }),
            EventKind::Toggle(v) => node
                .handlers
                .on_toggle
                .as_ref()
                .map(|f: &Rc<dyn Fn(bool) -> M>| f(*v)),
            EventKind::TextChanged(_)
            | EventKind::ImeAction
            | EventKind::DismissRequest
            | EventKind::LongClick
            | EventKind::Back => None,
        }
    }

    fn ancestors_enabled(&self, mut id: NodeId) -> bool {
        while id != NodeId::ROOT {
            let Some(n) = self.arena.get(id) else {
                return false;
            };
            if !n.props.enabled {
                return false;
            }
            id = n.parent;
        }
        true
    }

    /// Nodo vivo por identificador.
    pub(crate) fn node(&self, id: NodeId) -> Option<&Node<M>> {
        self.arena.get(id)
    }

    /// Hijos de un nodo vivo.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        self.arena
            .get(id)
            .map(|n| n.children.as_slice())
            .unwrap_or(&[])
    }

    /// Clave de un nodo vivo.
    pub fn key(&self, id: NodeId) -> Option<&Key> {
        self.arena.get(id).map(|n| &n.key)
    }

    /// Clase de un nodo vivo.
    pub fn kind(&self, id: NodeId) -> Option<Kind> {
        self.arena.get(id).map(|n| n.kind)
    }

    /// Modificadores y parámetros de colocación de un nodo vivo.
    pub fn layout_data(&self, id: NodeId) -> Option<(&Modifier, &ContainerParams)> {
        self.arena.get(id).map(|n| (&n.modifier, &n.params))
    }

    /// Propiedades de un nodo vivo.
    pub fn props(&self, id: NodeId) -> Option<&Props> {
        self.arena.get(id).map(|n| &n.props)
    }

    /// Identificador del nodo con esa etiqueta de prueba, si hay uno.
    pub fn find_by_tag(&self, tag: &str) -> Option<NodeId> {
        let mut stack = vec![NodeId::ROOT];
        while let Some(id) = stack.pop() {
            let n = self.arena.get(id)?;
            if n.props.test_tag.as_deref() == Some(tag) {
                return Some(id);
            }
            stack.extend(n.children.iter().rev());
        }
        None
    }
}

/// Comprueba claves únicas entre hermanos en toda la composición.
fn validate<M>(elements: &[Element<M>], path: &str) -> Result<(), ComposeError> {
    let mut seen = HashSet::with_capacity(elements.len());
    for el in elements {
        if !seen.insert(&el.key) {
            return Err(ComposeError::DuplicateKey {
                path: path.to_string(),
                key: el.key.to_string(),
            });
        }
    }
    for el in elements {
        if !el.children.is_empty() {
            validate(&el.children, &format!("{path}/{}", el.key))?;
        }
    }
    Ok(())
}
