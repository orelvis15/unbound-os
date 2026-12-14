//! Parches para el dibujante y su codificación binaria.
//!
//! Un lote se aplica entero y en orden: altas (`Create`, sin colocar), cambios
//! de propiedades (`Update`), bajas de subárboles (`Remove`) y la lista exacta
//! de hijos de cada contenedor que cambió (`Order`). `Layout` pide una nueva
//! pasada de medida aunque ninguna vista haya cambiado (solo modificadores).
//!
//! Formato (little endian), idéntico en `apps/uihost` (`PatchDecoder.java`):
//!
//! ```text
//! lote   = "UBP1" versión:u64 n:u32 op*
//! op     = 1 id:u64 padre:u64 clase:u8 n:u8 prop*   (Create)
//!        | 2 id:u64 n:u8 prop*                       (Update)
//!        | 3 id:u64                                  (Remove)
//!        | 4 padre:u64 n:u32 id:u64*                 (Order)
//!        | 5                                         (Layout)
//! prop   = etiqueta:u8 valor
//! cadena = n:u32 utf8[n]        opcional = 0 | 1 valor
//! panel  = 0 | 1 cadena | 2     (sin título, texto de la app, el de diálogo de M3)
//! ```
//!
//! Etiquetas de propiedad: 1 texto, 2 estilo, 3 color, 4 fondo, 5 radio de
//! esquina, 6 líneas, 7 habilitado, 8 marcado, 9 pulsable, 10 descripción,
//! 11 encabezado, 12 región activa, 13 etiqueta de prueba, 14 grupo de
//! selección, 15 pista, 16 teclado, 17 acción del teclado, 18 estilo de botón,
//! 19 título de panel, 20 fuente de imagen (cadena opcional), 21 pulsación
//! larga (u8) y 22 nombre de la acción de pulsación larga (cadena opcional).

use crate::id::NodeId;
use crate::props::{Color, ColorRole, Dp, Kind, Prop, TextStyle};

#[derive(Clone, Debug, PartialEq)]
pub enum Patch {
    Create {
        id: NodeId,
        parent: NodeId,
        kind: Kind,
        props: Vec<Prop>,
    },
    Update {
        id: NodeId,
        props: Vec<Prop>,
    },
    Remove {
        id: NodeId,
    },
    Order {
        parent: NodeId,
        children: Vec<NodeId>,
    },
    Layout,
}

pub const MAGIC: &[u8; 4] = b"UBP1";

mod tag {
    pub const CREATE: u8 = 1;
    pub const UPDATE: u8 = 2;
    pub const REMOVE: u8 = 3;
    pub const ORDER: u8 = 4;
    pub const LAYOUT: u8 = 5;

    pub const TEXT: u8 = 1;
    pub const STYLE: u8 = 2;
    pub const COLOR: u8 = 3;
    pub const BACKGROUND: u8 = 4;
    pub const CORNER_RADIUS: u8 = 5;
    pub const MAX_LINES: u8 = 6;
    pub const ENABLED: u8 = 7;
    pub const CHECKED: u8 = 8;
    pub const CLICKABLE: u8 = 9;
    pub const DESCRIPTION: u8 = 10;
    pub const HEADING: u8 = 11;
    pub const LIVE_REGION: u8 = 12;
    pub const TEST_TAG: u8 = 13;
    pub const SELECTABLE_GROUP: u8 = 14;
    pub const HINT: u8 = 15;
    pub const KEYBOARD: u8 = 16;
    pub const IME_HANDLER: u8 = 17;
    pub const BUTTON_STYLE: u8 = 18;
    pub const PANE_TITLE: u8 = 19;
    pub const IMAGE: u8 = 20;
    pub const LONG_CLICKABLE: u8 = 21;
    pub const LONG_CLICK_LABEL: u8 = 22;
    pub const MONOSPACE: u8 = 23;
}

/// Codifica un lote.
pub fn encode(version: u64, patches: &[Patch]) -> Vec<u8> {
    let mut w = Vec::with_capacity(64 + patches.len() * 24);
    w.extend_from_slice(MAGIC);
    w.extend_from_slice(&version.to_le_bytes());
    put_u32(&mut w, patches.len());
    for p in patches {
        match p {
            Patch::Create {
                id,
                parent,
                kind,
                props,
            } => {
                w.push(tag::CREATE);
                w.extend_from_slice(&id.to_u64().to_le_bytes());
                w.extend_from_slice(&parent.to_u64().to_le_bytes());
                w.push(*kind as u8);
                put_props(&mut w, props);
            }
            Patch::Update { id, props } => {
                w.push(tag::UPDATE);
                w.extend_from_slice(&id.to_u64().to_le_bytes());
                put_props(&mut w, props);
            }
            Patch::Remove { id } => {
                w.push(tag::REMOVE);
                w.extend_from_slice(&id.to_u64().to_le_bytes());
            }
            Patch::Order { parent, children } => {
                w.push(tag::ORDER);
                w.extend_from_slice(&parent.to_u64().to_le_bytes());
                put_u32(&mut w, children.len());
                for c in children {
                    w.extend_from_slice(&c.to_u64().to_le_bytes());
                }
            }
            Patch::Layout => w.push(tag::LAYOUT),
        }
    }
    w
}

fn put_u32(w: &mut Vec<u8>, n: usize) {
    let n = u32::try_from(n).expect("lote demasiado grande");
    w.extend_from_slice(&n.to_le_bytes());
}

fn put_str(w: &mut Vec<u8>, s: &str) {
    put_u32(w, s.len());
    w.extend_from_slice(s.as_bytes());
}

fn put_opt_str(w: &mut Vec<u8>, s: &Option<String>) {
    match s {
        Some(s) => {
            w.push(1);
            put_str(w, s);
        }
        None => w.push(0),
    }
}

/// Color opcional: 0 = ninguno, 1 = ARGB (u32), 2 = rol de Material 3 (u8).
fn put_opt_color(w: &mut Vec<u8>, c: &Option<Color>) {
    match c {
        Some(Color::Argb(v)) => {
            w.push(1);
            w.extend_from_slice(&v.to_le_bytes());
        }
        Some(Color::Role(r)) => {
            w.push(2);
            w.push(*r as u8);
        }
        None => w.push(0),
    }
}

fn put_props(w: &mut Vec<u8>, props: &[Prop]) {
    w.push(u8::try_from(props.len()).expect("más de 255 propiedades"));
    for p in props {
        match p {
            Prop::Text(s) => {
                w.push(tag::TEXT);
                put_str(w, s);
            }
            Prop::Style(s) => {
                w.push(tag::STYLE);
                w.push(*s as u8);
            }
            Prop::Color(c) => {
                w.push(tag::COLOR);
                put_opt_color(w, c);
            }
            Prop::Background(c) => {
                w.push(tag::BACKGROUND);
                put_opt_color(w, c);
            }
            Prop::CornerRadius(d) => {
                w.push(tag::CORNER_RADIUS);
                w.extend_from_slice(&d.0.to_le_bytes());
            }
            Prop::MaxLines(n) => {
                w.push(tag::MAX_LINES);
                w.extend_from_slice(&n.to_le_bytes());
            }
            Prop::Enabled(b) => {
                w.push(tag::ENABLED);
                w.push(u8::from(*b));
            }
            Prop::Checked(b) => {
                w.push(tag::CHECKED);
                w.push(u8::from(*b));
            }
            Prop::Clickable(b) => {
                w.push(tag::CLICKABLE);
                w.push(u8::from(*b));
            }
            Prop::Description(s) => {
                w.push(tag::DESCRIPTION);
                put_opt_str(w, s);
            }
            Prop::Heading(b) => {
                w.push(tag::HEADING);
                w.push(u8::from(*b));
            }
            Prop::LiveRegion(b) => {
                w.push(tag::LIVE_REGION);
                w.push(u8::from(*b));
            }
            Prop::TestTag(s) => {
                w.push(tag::TEST_TAG);
                put_opt_str(w, s);
            }
            Prop::SelectableGroup(b) => {
                w.push(tag::SELECTABLE_GROUP);
                w.push(u8::from(*b));
            }
            Prop::Hint(s) => {
                w.push(tag::HINT);
                put_opt_str(w, s);
            }
            Prop::Keyboard(k) => {
                w.push(tag::KEYBOARD);
                w.extend_from_slice(&k.to_bits().to_le_bytes());
            }
            Prop::ImeHandler(b) => {
                w.push(tag::IME_HANDLER);
                w.push(u8::from(*b));
            }
            Prop::ButtonStyle(b) => {
                w.push(tag::BUTTON_STYLE);
                w.push(*b as u8);
            }
            Prop::PaneTitle(t) => {
                w.push(tag::PANE_TITLE);
                match t {
                    None => w.push(0),
                    Some(crate::props::PaneTitle::Text(text)) => {
                        w.push(1);
                        put_str(w, text);
                    }
                    Some(crate::props::PaneTitle::Dialog) => w.push(2),
                }
            }
            Prop::Image(s) => {
                w.push(tag::IMAGE);
                put_opt_str(w, s);
            }
            Prop::LongClickable(b) => {
                w.push(tag::LONG_CLICKABLE);
                w.push(u8::from(*b));
            }
            Prop::LongClickLabel(s) => {
                w.push(tag::LONG_CLICK_LABEL);
                put_opt_str(w, s);
            }
            Prop::Monospace(b) => {
                w.push(tag::MONOSPACE);
                w.push(u8::from(*b));
            }
        }
    }
}

/// Error de decodificación (solo pruebas y diagnóstico: el anfitrión de
/// producción decodifica en Java).
#[derive(Debug, PartialEq, Eq)]
pub struct DecodeError(pub &'static str);

/// Decodifica un lote; inversa exacta de [`encode`].
pub fn decode(bytes: &[u8]) -> Result<(u64, Vec<Patch>), DecodeError> {
    let mut r = Reader { b: bytes, i: 0 };
    if r.take(4)? != MAGIC {
        return Err(DecodeError("magic"));
    }
    let version = r.u64()?;
    let n = r.u32()? as usize;
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let p = match r.u8()? {
            tag::CREATE => {
                let id = NodeId::from_u64(r.u64()?);
                let parent = NodeId::from_u64(r.u64()?);
                let kind = Kind::from_u8(r.u8()?).ok_or(DecodeError("kind"))?;
                let props = r.props()?;
                Patch::Create {
                    id,
                    parent,
                    kind,
                    props,
                }
            }
            tag::UPDATE => {
                let id = NodeId::from_u64(r.u64()?);
                Patch::Update {
                    id,
                    props: r.props()?,
                }
            }
            tag::REMOVE => Patch::Remove {
                id: NodeId::from_u64(r.u64()?),
            },
            tag::ORDER => {
                let parent = NodeId::from_u64(r.u64()?);
                let k = r.u32()? as usize;
                let mut children = Vec::with_capacity(k.min(4096));
                for _ in 0..k {
                    children.push(NodeId::from_u64(r.u64()?));
                }
                Patch::Order { parent, children }
            }
            tag::LAYOUT => Patch::Layout,
            _ => return Err(DecodeError("op")),
        };
        out.push(p);
    }
    if r.i != bytes.len() {
        return Err(DecodeError("trailing"));
    }
    Ok((version, out))
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.i.checked_add(n).ok_or(DecodeError("len"))?;
        let s = self.b.get(self.i..end).ok_or(DecodeError("eof"))?;
        self.i = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }

    fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8")))
    }

    fn bool(&mut self) -> Result<bool, DecodeError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError("bool")),
        }
    }

    fn string(&mut self) -> Result<String, DecodeError> {
        let n = self.u32()? as usize;
        let s = self.take(n)?;
        String::from_utf8(s.to_vec()).map_err(|_| DecodeError("utf8"))
    }

    fn opt_string(&mut self) -> Result<Option<String>, DecodeError> {
        Ok(if self.bool()? {
            Some(self.string()?)
        } else {
            None
        })
    }

    fn opt_color(&mut self) -> Result<Option<Color>, DecodeError> {
        Ok(match self.u8()? {
            0 => None,
            1 => Some(Color::Argb(self.u32()?)),
            2 => Some(Color::Role(
                ColorRole::from_u8(self.u8()?).ok_or(DecodeError("color role"))?,
            )),
            _ => return Err(DecodeError("color")),
        })
    }

    fn props(&mut self) -> Result<Vec<Prop>, DecodeError> {
        let n = self.u8()?;
        let mut v = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            v.push(match self.u8()? {
                tag::TEXT => Prop::Text(self.string()?),
                tag::STYLE => {
                    Prop::Style(TextStyle::from_u8(self.u8()?).ok_or(DecodeError("style"))?)
                }
                tag::COLOR => Prop::Color(self.opt_color()?),
                tag::BACKGROUND => Prop::Background(self.opt_color()?),
                tag::CORNER_RADIUS => {
                    Prop::CornerRadius(Dp(f32::from_le_bytes(self.take(4)?.try_into().expect("4"))))
                }
                tag::MAX_LINES => {
                    Prop::MaxLines(u16::from_le_bytes(self.take(2)?.try_into().expect("2")))
                }
                tag::ENABLED => Prop::Enabled(self.bool()?),
                tag::CHECKED => Prop::Checked(self.bool()?),
                tag::CLICKABLE => Prop::Clickable(self.bool()?),
                tag::DESCRIPTION => Prop::Description(self.opt_string()?),
                tag::HEADING => Prop::Heading(self.bool()?),
                tag::LIVE_REGION => Prop::LiveRegion(self.bool()?),
                tag::TEST_TAG => Prop::TestTag(self.opt_string()?),
                tag::SELECTABLE_GROUP => Prop::SelectableGroup(self.bool()?),
                tag::HINT => Prop::Hint(self.opt_string()?),
                tag::IME_HANDLER => Prop::ImeHandler(self.bool()?),
                tag::BUTTON_STYLE => Prop::ButtonStyle(
                    crate::props::ButtonStyle::from_u8(self.u8()?)
                        .ok_or(DecodeError("estilo de botón"))?,
                ),
                tag::PANE_TITLE => Prop::PaneTitle(match self.u8()? {
                    0 => None,
                    1 => Some(crate::props::PaneTitle::Text(self.string()?)),
                    2 => Some(crate::props::PaneTitle::Dialog),
                    _ => return Err(DecodeError("título de panel")),
                }),
                tag::IMAGE => Prop::Image(self.opt_string()?),
                tag::LONG_CLICKABLE => Prop::LongClickable(self.bool()?),
                tag::LONG_CLICK_LABEL => Prop::LongClickLabel(self.opt_string()?),
                tag::MONOSPACE => Prop::Monospace(self.bool()?),
                tag::KEYBOARD => {
                    let v = self.u32()?;
                    Prop::Keyboard(
                        crate::props::KeyboardOptions::from_bits(v)
                            .ok_or(DecodeError("teclado"))?,
                    )
                }
                _ => return Err(DecodeError("prop")),
            });
        }
        Ok(v)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Lote de referencia: el decodificador Java (`PatchDecoderTest`) usa los
    /// mismos bytes, así que cualquier cambio de formato rompe ambas pruebas.
    pub(crate) fn golden_batch() -> (u64, Vec<Patch>) {
        let a = NodeId {
            index: 1,
            generation: 0,
        };
        let b = NodeId {
            index: 2,
            generation: 3,
        };
        (
            7,
            vec![
                Patch::Create {
                    id: a,
                    parent: NodeId::ROOT,
                    kind: Kind::Column,
                    props: vec![
                        Prop::Background(Some(Color::Argb(0xff10_2030))),
                        Prop::Color(Some(Color::Role(ColorRole::OnPrimaryContainer))),
                        Prop::CornerRadius(Dp(8.5)),
                        Prop::SelectableGroup(true),
                        Prop::PaneTitle(None),
                    ],
                },
                Patch::Create {
                    id: b,
                    parent: a,
                    kind: Kind::Button,
                    props: vec![
                        Prop::Text("Sumar ñ ✓".into()),
                        Prop::Style(TextStyle::Label),
                        Prop::Clickable(true),
                        Prop::TestTag(Some("add".into())),
                        Prop::Description(None),
                        Prop::MaxLines(2),
                        Prop::Hint(Some("Escribe…".into())),
                        Prop::Keyboard(crate::props::KeyboardOptions {
                            capitalization: crate::props::Capitalization::Sentences,
                            auto_correct: false,
                            keyboard_type: crate::props::KeyboardType::Email,
                            ime_action: crate::props::ImeAction::Send,
                            single_line: true,
                        }),
                        Prop::ImeHandler(true),
                        Prop::ButtonStyle(crate::props::ButtonStyle::Text),
                        Prop::PaneTitle(Some(crate::props::PaneTitle::Text("Diálogo".into()))),
                        Prop::LongClickable(true),
                        Prop::LongClickLabel(Some("Añadir a favoritas".into())),
                    ],
                },
                Patch::Create {
                    id: NodeId {
                        index: 3,
                        generation: 1,
                    },
                    parent: a,
                    kind: Kind::Image,
                    props: vec![
                        Prop::Image(Some("app:com.example/.Main#0".into())),
                        Prop::LongClickLabel(None),
                    ],
                },
                Patch::Order {
                    parent: a,
                    children: vec![b],
                },
                Patch::Order {
                    parent: NodeId::ROOT,
                    children: vec![a],
                },
                Patch::Update {
                    id: b,
                    props: vec![
                        Prop::Enabled(false),
                        Prop::Checked(true),
                        Prop::Heading(true),
                        Prop::LiveRegion(true),
                        Prop::Color(None),
                        Prop::PaneTitle(Some(crate::props::PaneTitle::Dialog)),
                        Prop::Image(None),
                        Prop::Monospace(true),
                    ],
                },
                Patch::Remove { id: b },
                Patch::Layout,
            ],
        )
    }

    pub(crate) const GOLDEN_HEX: &str = include_str!("../tests/golden/patch-batch-v1.hex");

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn golden_bytes_are_stable() {
        let (v, p) = golden_batch();
        let got = hex(&encode(v, &p));
        // Solo al cambiar el formato a propósito (y con el decodificador Java).
        if std::env::var_os("UNBOUND_UPDATE_GOLDEN").is_some() {
            let path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/golden/patch-batch-v1.hex"
            );
            std::fs::write(path, format!("{got}\n")).expect("escribir golden");
            return;
        }
        assert_eq!(got, GOLDEN_HEX.trim());
    }

    #[test]
    fn round_trip() {
        let (v, p) = golden_batch();
        assert_eq!(decode(&encode(v, &p)), Ok((v, p)));
    }

    #[test]
    fn rejects_truncated_and_trailing_data() {
        let (v, p) = golden_batch();
        let bytes = encode(v, &p);
        for cut in [0, 3, 4, 12, 16, bytes.len() - 1] {
            assert!(decode(&bytes[..cut]).is_err(), "corte en {cut}");
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert_eq!(decode(&extra), Err(DecodeError("trailing")));
        let mut bad = bytes;
        bad[0] = b'X';
        assert_eq!(decode(&bad), Err(DecodeError("magic")));
    }
}
