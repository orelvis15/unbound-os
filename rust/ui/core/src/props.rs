//! Tipos de nodo, propiedades y modificadores que declara una aplicación.
//!
//! Los modificadores de medida y colocación tienen la semántica de Compose
//! (`Modifier.padding`, `fillMaxWidth`, `weight`…) y se aplican en orden; el
//! motor de colocación (`unbound-ui-layout`) los interpreta. Las propiedades
//! visuales y semánticas viajan al dibujante en los parches.

/// Densidad independiente del dispositivo, como `Dp` de Compose.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Dp(pub f32);

/// Atajo: `dp(16.0)`.
pub fn dp(v: f32) -> Dp {
    Dp(v)
}

/// Color de un nodo: un ARGB fijo o un rol del esquema de color de
/// Material 3, que el anfitrión resuelve con el tema vigente (claro u oscuro),
/// como `MaterialTheme.colorScheme.primaryContainer` en Compose.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Argb(u32),
    Role(ColorRole),
}

/// Roles del esquema de color de Material 3 (`ColorScheme`). Los valores son
/// los de `lightColorScheme()`/`darkColorScheme()` de material3 1.4.0.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ColorRole {
    Primary = 0,
    OnPrimary = 1,
    PrimaryContainer = 2,
    OnPrimaryContainer = 3,
    Surface = 4,
    OnSurface = 5,
    OnSurfaceVariant = 6,
}

impl ColorRole {
    pub fn from_u8(v: u8) -> Option<ColorRole> {
        Some(match v {
            0 => ColorRole::Primary,
            1 => ColorRole::OnPrimary,
            2 => ColorRole::PrimaryContainer,
            3 => ColorRole::OnPrimaryContainer,
            4 => ColorRole::Surface,
            5 => ColorRole::OnSurface,
            6 => ColorRole::OnSurfaceVariant,
            _ => return None,
        })
    }
}

impl From<ColorRole> for Color {
    fn from(r: ColorRole) -> Color {
        Color::Role(r)
    }
}

/// Clase de nodo. Los contenedores los coloca Rust; las hojas las mide el
/// anfitrión (en Android, la vista nativa correspondiente).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Kind {
    Column = 1,
    Row = 2,
    Box = 3,
    /// Contenedor con desplazamiento vertical.
    VerticalScroll = 4,
    /// Lista perezosa vertical (`LazyColumn`): solo se componen los elementos
    /// visibles y los que pide la medida.
    LazyColumn = 5,
    Text = 10,
    Button = 11,
    Switch = 12,
    Spacer = 13,
    /// Opción de un grupo de selección única (`RadioButton` + `selectable`).
    Radio = 14,
}

impl Kind {
    pub fn is_container(self) -> bool {
        matches!(
            self,
            Kind::Column | Kind::Row | Kind::Box | Kind::VerticalScroll | Kind::LazyColumn
        )
    }

    pub fn from_u8(v: u8) -> Option<Kind> {
        Some(match v {
            1 => Kind::Column,
            2 => Kind::Row,
            3 => Kind::Box,
            4 => Kind::VerticalScroll,
            5 => Kind::LazyColumn,
            10 => Kind::Text,
            11 => Kind::Button,
            12 => Kind::Switch,
            13 => Kind::Spacer,
            14 => Kind::Radio,
            _ => return None,
        })
    }
}

/// Escala tipográfica (la de Material 3; el anfitrión fija tamaños y pesos).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum TextStyle {
    #[default]
    Body = 0,
    BodySmall = 1,
    Label = 2,
    Title = 3,
    Headline = 4,
    /// `bodyMedium`: 14/20 sp.
    BodyMedium = 5,
    /// `labelSmall`: 11/16 sp, peso 500.
    LabelSmall = 6,
    /// `titleMedium`: 16/24 sp, peso 500.
    TitleMedium = 7,
}

impl TextStyle {
    pub fn from_u8(v: u8) -> Option<TextStyle> {
        Some(match v {
            0 => TextStyle::Body,
            1 => TextStyle::BodySmall,
            2 => TextStyle::Label,
            3 => TextStyle::Title,
            4 => TextStyle::Headline,
            5 => TextStyle::BodyMedium,
            6 => TextStyle::LabelSmall,
            7 => TextStyle::TitleMedium,
            _ => return None,
        })
    }
}

/// Alineación horizontal de un hijo (o de los hijos de una columna).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Horizontal {
    #[default]
    Start,
    CenterHorizontally,
    End,
}

/// Alineación vertical de un hijo (o de los hijos de una fila).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Vertical {
    #[default]
    Top,
    CenterVertically,
    Bottom,
}

/// Alineación en dos ejes (para `Box`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Alignment {
    #[default]
    TopStart,
    TopCenter,
    TopEnd,
    CenterStart,
    Center,
    CenterEnd,
    BottomStart,
    BottomCenter,
    BottomEnd,
}

/// Reparto del espacio en el eje principal, como `Arrangement` de Compose.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub enum Arrangement {
    /// Inicio del eje (Start en filas, Top en columnas).
    #[default]
    Start,
    End,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
    /// Separación fija entre hijos.
    SpacedBy(Dp),
}

/// Elemento de la cadena de modificadores, en orden de aplicación.
#[derive(Clone, Debug, PartialEq)]
pub enum Mod {
    Padding {
        start: Dp,
        top: Dp,
        end: Dp,
        bottom: Dp,
    },
    Width(Dp),
    Height(Dp),
    Size(Dp, Dp),
    SizeIn {
        min_width: Option<Dp>,
        max_width: Option<Dp>,
        min_height: Option<Dp>,
        max_height: Option<Dp>,
    },
    FillMaxWidth(f32),
    FillMaxHeight(f32),
    FillMaxSize(f32),
    WrapContentWidth(Horizontal),
    WrapContentHeight(Vertical),
    Offset(Dp, Dp),
    AspectRatio(f32),
    /// Dato para el padre `Row`/`Column`.
    Weight {
        weight: f32,
        fill: bool,
    },
    /// Dato para el padre `Column`.
    AlignHorizontal(Horizontal),
    /// Dato para el padre `Row`.
    AlignVertical(Vertical),
    /// Dato para el padre `Box`.
    Align(Alignment),
}

/// Cadena de modificadores: `Modifier::new().padding(16.0).fill_max_width()`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Modifier(pub Vec<Mod>);

impl Modifier {
    pub fn new() -> Modifier {
        Modifier(Vec::new())
    }

    fn with(mut self, m: Mod) -> Modifier {
        self.0.push(m);
        self
    }

    pub fn padding(self, all: f32) -> Modifier {
        self.with(Mod::Padding {
            start: Dp(all),
            top: Dp(all),
            end: Dp(all),
            bottom: Dp(all),
        })
    }

    pub fn padding_xy(self, horizontal: f32, vertical: f32) -> Modifier {
        self.with(Mod::Padding {
            start: Dp(horizontal),
            top: Dp(vertical),
            end: Dp(horizontal),
            bottom: Dp(vertical),
        })
    }

    pub fn padding_each(self, start: f32, top: f32, end: f32, bottom: f32) -> Modifier {
        self.with(Mod::Padding {
            start: Dp(start),
            top: Dp(top),
            end: Dp(end),
            bottom: Dp(bottom),
        })
    }

    pub fn width(self, v: f32) -> Modifier {
        self.with(Mod::Width(Dp(v)))
    }

    pub fn height(self, v: f32) -> Modifier {
        self.with(Mod::Height(Dp(v)))
    }

    pub fn size(self, w: f32, h: f32) -> Modifier {
        self.with(Mod::Size(Dp(w), Dp(h)))
    }

    /// `sizeIn(minWidth, maxWidth, minHeight, maxHeight)`.
    pub fn size_in(
        self,
        min_width: Option<f32>,
        max_width: Option<f32>,
        min_height: Option<f32>,
        max_height: Option<f32>,
    ) -> Modifier {
        self.with(Mod::SizeIn {
            min_width: min_width.map(Dp),
            max_width: max_width.map(Dp),
            min_height: min_height.map(Dp),
            max_height: max_height.map(Dp),
        })
    }

    pub fn height_in(self, min: Option<f32>, max: Option<f32>) -> Modifier {
        self.with(Mod::SizeIn {
            min_width: None,
            max_width: None,
            min_height: min.map(Dp),
            max_height: max.map(Dp),
        })
    }

    pub fn width_in(self, min: Option<f32>, max: Option<f32>) -> Modifier {
        self.with(Mod::SizeIn {
            min_width: min.map(Dp),
            max_width: max.map(Dp),
            min_height: None,
            max_height: None,
        })
    }

    pub fn fill_max_width(self) -> Modifier {
        self.with(Mod::FillMaxWidth(1.0))
    }

    pub fn fill_max_height(self) -> Modifier {
        self.with(Mod::FillMaxHeight(1.0))
    }

    pub fn fill_max_size(self) -> Modifier {
        self.with(Mod::FillMaxSize(1.0))
    }

    pub fn wrap_content_width(self, align: Horizontal) -> Modifier {
        self.with(Mod::WrapContentWidth(align))
    }

    pub fn wrap_content_height(self, align: Vertical) -> Modifier {
        self.with(Mod::WrapContentHeight(align))
    }

    pub fn offset(self, x: f32, y: f32) -> Modifier {
        self.with(Mod::Offset(Dp(x), Dp(y)))
    }

    pub fn aspect_ratio(self, ratio: f32) -> Modifier {
        self.with(Mod::AspectRatio(ratio))
    }

    pub fn weight(self, weight: f32) -> Modifier {
        self.with(Mod::Weight { weight, fill: true })
    }

    pub fn weight_no_fill(self, weight: f32) -> Modifier {
        self.with(Mod::Weight {
            weight,
            fill: false,
        })
    }

    pub fn align_h(self, a: Horizontal) -> Modifier {
        self.with(Mod::AlignHorizontal(a))
    }

    pub fn align_v(self, a: Vertical) -> Modifier {
        self.with(Mod::AlignVertical(a))
    }

    pub fn align(self, a: Alignment) -> Modifier {
        self.with(Mod::Align(a))
    }
}

/// Parámetros de colocación propios de cada contenedor.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ContainerParams {
    /// Eje principal de `Row`/`Column`.
    pub arrangement: Arrangement,
    /// Eje cruzado de `Column`.
    pub horizontal: Horizontal,
    /// Eje cruzado de `Row`.
    pub vertical: Vertical,
    /// Contenido de `Box`.
    pub content_alignment: Alignment,
    /// Datos de `LazyColumn`.
    pub lazy: Option<LazyParams>,
}

/// Datos de una lista perezosa que necesita la medida.
#[derive(Clone, Debug, PartialEq)]
pub struct LazyParams {
    /// Clave de cada elemento, en orden. Las da la app (estables y únicas),
    /// como `items(key = …)`; la medida las consulta también para elementos
    /// sin componer, para conservar la posición por clave.
    pub keys: std::rc::Rc<[u64]>,
    /// Índice del primer hijo compuesto: el hijo `k` es el elemento `first + k`.
    pub first: usize,
    /// `contentPadding` (inicio, arriba, fin, abajo).
    pub content_padding: [Dp; 4],
}

/// Propiedades visuales y semánticas de un nodo (lo que ve el dibujante).
#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub text: String,
    pub style: TextStyle,
    pub color: Option<Color>,
    pub background: Option<Color>,
    pub corner_radius: Dp,
    pub max_lines: u16,
    pub enabled: bool,
    pub checked: bool,
    /// Tiene manejador de toque (o de cambio, en un interruptor).
    pub clickable: bool,
    /// Etiqueta accesible cuando el texto visible no basta.
    pub description: Option<String>,
    /// Encabezado para la navegación por encabezados de TalkBack.
    pub heading: bool,
    /// Anuncio automático de cambios (región activa, «polite»).
    pub live_region: bool,
    /// Identificador para pruebas (resource-id en UiAutomator).
    pub test_tag: Option<String>,
    /// Grupo de opciones de selección única (`Modifier.selectableGroup()`):
    /// TalkBack anuncia la posición («1 de 3»).
    pub selectable_group: bool,
}

impl Default for Props {
    fn default() -> Self {
        Props {
            text: String::new(),
            style: TextStyle::Body,
            color: None,
            background: None,
            corner_radius: Dp(0.0),
            max_lines: 0,
            enabled: true,
            checked: false,
            clickable: false,
            description: None,
            heading: false,
            live_region: false,
            test_tag: None,
            selectable_group: false,
        }
    }
}

/// Una propiedad con su valor: unidad de los parches.
#[derive(Clone, Debug, PartialEq)]
pub enum Prop {
    Text(String),
    Style(TextStyle),
    Color(Option<Color>),
    Background(Option<Color>),
    CornerRadius(Dp),
    MaxLines(u16),
    Enabled(bool),
    Checked(bool),
    Clickable(bool),
    Description(Option<String>),
    Heading(bool),
    LiveRegion(bool),
    TestTag(Option<String>),
    SelectableGroup(bool),
}

impl Props {
    /// Todas las propiedades distintas del valor por defecto (alta de nodo).
    pub fn all(&self) -> Vec<Prop> {
        self.diff(&Props::default())
    }

    /// Propiedades de `self` que difieren de `old`, en orden fijo.
    pub fn diff(&self, old: &Props) -> Vec<Prop> {
        let mut out = Vec::new();
        if self.text != old.text {
            out.push(Prop::Text(self.text.clone()));
        }
        if self.style != old.style {
            out.push(Prop::Style(self.style));
        }
        if self.color != old.color {
            out.push(Prop::Color(self.color));
        }
        if self.background != old.background {
            out.push(Prop::Background(self.background));
        }
        if self.corner_radius != old.corner_radius {
            out.push(Prop::CornerRadius(self.corner_radius));
        }
        if self.max_lines != old.max_lines {
            out.push(Prop::MaxLines(self.max_lines));
        }
        if self.enabled != old.enabled {
            out.push(Prop::Enabled(self.enabled));
        }
        if self.checked != old.checked {
            out.push(Prop::Checked(self.checked));
        }
        if self.clickable != old.clickable {
            out.push(Prop::Clickable(self.clickable));
        }
        if self.description != old.description {
            out.push(Prop::Description(self.description.clone()));
        }
        if self.heading != old.heading {
            out.push(Prop::Heading(self.heading));
        }
        if self.live_region != old.live_region {
            out.push(Prop::LiveRegion(self.live_region));
        }
        if self.test_tag != old.test_tag {
            out.push(Prop::TestTag(self.test_tag.clone()));
        }
        if self.selectable_group != old.selectable_group {
            out.push(Prop::SelectableGroup(self.selectable_group));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_lists_only_changed_fields_in_fixed_order() {
        let a = Props {
            text: "A".into(),
            ..Props::default()
        };
        let b = Props {
            text: "B".into(),
            enabled: false,
            ..a.clone()
        };
        assert_eq!(
            b.diff(&a),
            vec![Prop::Text("B".into()), Prop::Enabled(false)]
        );
        assert!(a.diff(&a).is_empty());
        assert_eq!(a.all(), vec![Prop::Text("A".into())]);
    }

    #[test]
    fn kind_codes_round_trip() {
        for k in [
            Kind::Column,
            Kind::Row,
            Kind::Box,
            Kind::VerticalScroll,
            Kind::Text,
            Kind::Button,
            Kind::Switch,
            Kind::Spacer,
            Kind::Radio,
        ] {
            assert_eq!(Kind::from_u8(k as u8), Some(k));
        }
        assert_eq!(Kind::from_u8(99), None);
    }

    #[test]
    fn modifier_chain_keeps_order() {
        let m = Modifier::new().padding(8.0).fill_max_width().weight(1.0);
        assert_eq!(
            m.0,
            vec![
                Mod::Padding {
                    start: Dp(8.0),
                    top: Dp(8.0),
                    end: Dp(8.0),
                    bottom: Dp(8.0)
                },
                Mod::FillMaxWidth(1.0),
                Mod::Weight {
                    weight: 1.0,
                    fill: true
                },
            ]
        );
    }
}
