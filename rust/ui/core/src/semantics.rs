//! Árbol semántico paralelo (§21, §23 de la Parte II): lo que una persona con
//! lector de pantalla puede percibir y accionar. Con el dibujante de vistas de
//! Android lo materializan las propias vistas; esta instantánea sirve para
//! pruebas y para compararla con el volcado de UiAutomator en el emulador.

use crate::id::NodeId;
use crate::props::Kind;
use crate::tree::Tree;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// Contenedor sin significado propio.
    Group,
    Text,
    Button,
    Switch,
    /// Opción de selección única; `checked` es si está elegida.
    RadioButton,
    /// Hueco sin contenido (no se anuncia).
    None,
    /// Lista con desplazamiento (`LazyColumn`).
    List,
    /// Campo de texto editable.
    TextField,
    /// Diálogo (`Modifier.semantics { dialog() }`), en su propia ventana.
    Dialog,
    /// Imagen (`Role.Image`); sin descripción no se anuncia.
    Image,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SemanticsNode {
    pub id: NodeId,
    pub role: Role,
    /// Lo que se anuncia: la descripción si existe, si no el texto.
    pub label: String,
    pub enabled: bool,
    /// Solo en interruptores y opciones.
    pub checked: Option<bool>,
    pub heading: bool,
    pub live_region: bool,
    /// Ofrece la acción de pulsar (o de alternar en un interruptor).
    pub clickable: bool,
    /// Ofrece la acción de pulsación larga, con su nombre si lo hay.
    pub long_clickable: bool,
    pub long_click_label: Option<String>,
    pub test_tag: Option<String>,
    /// Contenedor de opciones de selección única.
    pub selectable_group: bool,
    pub pane_title: Option<crate::props::PaneTitle>,
    pub children: Vec<SemanticsNode>,
}

impl<M: Clone + 'static> Tree<M> {
    /// Instantánea del árbol semántico publicado, desde la raíz.
    pub fn semantics(&self) -> SemanticsNode {
        self.semantics_of(NodeId::ROOT, true)
    }

    fn semantics_of(&self, id: NodeId, parent_enabled: bool) -> SemanticsNode {
        let node = self.node(id).expect("nodo vivo");
        let p = &node.props;
        let enabled = parent_enabled && p.enabled;
        let role = match node.kind {
            Kind::Column | Kind::Row | Kind::Box | Kind::VerticalScroll | Kind::DialogButtons => {
                Role::Group
            }
            // Otra ventana: su contenido es otro árbol para TalkBack.
            Kind::Dialog => Role::Dialog,
            Kind::Text => Role::Text,
            Kind::Button => Role::Button,
            Kind::Switch => Role::Switch,
            Kind::Radio => Role::RadioButton,
            Kind::Spacer => Role::None,
            Kind::LazyColumn => Role::List,
            Kind::TextField => Role::TextField,
            Kind::Image => Role::Image,
        };
        SemanticsNode {
            id,
            role,
            label: p.description.clone().unwrap_or_else(|| p.text.clone()),
            enabled,
            checked: matches!(node.kind, Kind::Switch | Kind::Radio).then_some(p.checked),
            heading: p.heading,
            live_region: p.live_region,
            clickable: p.clickable && enabled,
            long_clickable: p.long_clickable && enabled,
            long_click_label: p.long_click_label.clone(),
            test_tag: p.test_tag.clone(),
            selectable_group: p.selectable_group,
            pane_title: p.pane_title.clone(),
            children: node
                .children
                .iter()
                .map(|c| self.semantics_of(*c, enabled))
                .collect(),
        }
    }
}

impl SemanticsNode {
    /// Recorre en preorden (orden de lectura de TalkBack con vistas anidadas).
    pub fn walk(&self) -> Vec<&SemanticsNode> {
        let mut out = vec![self];
        for c in &self.children {
            out.extend(c.walk());
        }
        out
    }

    /// Primer nodo con esa etiqueta de prueba.
    pub fn find(&self, tag: &str) -> Option<&SemanticsNode> {
        self.walk()
            .into_iter()
            .find(|n| n.test_tag.as_deref() == Some(tag))
    }
}
