//! Órdenes genéricas que ofrece todo anfitrión (`BuiltinActions.java`), para
//! [`crate::Ctx::call`]. Responden `Ok` vacío si se hicieron y `Unavailable`
//! si no.

/// `Toast.makeText(…).show()`.
pub const TOAST: &str = "unbound.toast";
/// `ClipboardManager.setPrimaryClip(ClipData.newPlainText(etiqueta, texto))`.
pub const CLIPBOARD_COPY: &str = "unbound.clipboard.copy";
/// Quita el foco y oculta el teclado (`clearFocus()` y
/// `keyboardController.hide()` en Compose). Sin argumentos.
pub const CLEAR_FOCUS: &str = "unbound.focus.clear";

/// Argumentos de [`TOAST`]: `duración:u8 texto:utf8` (0 `LENGTH_SHORT`,
/// 1 `LENGTH_LONG`).
pub fn toast(text: &str, long: bool) -> Vec<u8> {
    let mut v = Vec::with_capacity(1 + text.len());
    v.push(u8::from(long));
    v.extend_from_slice(text.as_bytes());
    v
}

/// Argumentos de [`CLIPBOARD_COPY`]: `etiqueta:cadena texto:cadena`, cada
/// cadena como `n:u32 utf8[n]`.
pub fn clipboard_copy(label: &str, text: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(8 + label.len() + text.len());
    for s in [label, text] {
        v.extend_from_slice(&(s.len() as u32).to_le_bytes());
        v.extend_from_slice(s.as_bytes());
    }
    v
}

/// Fuente que ofrece todo anfitrión: cada `onNewIntent` de la actividad
/// (por ejemplo, Inicio con el lanzador ya delante). Datos `[1, señales:u8]`,
/// que decodifica [`NewIntent::decode`].
pub const NEW_INTENT: &str = "unbound.activity.newIntent";

/// Un `onNewIntent`, con las señales que usa `Launcher.onNewIntent` de
/// Launcher3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewIntent {
    /// La ventana tenía el foco y el intent no trae
    /// `FLAG_ACTIVITY_BROUGHT_TO_FRONT` (`alreadyOnHome`).
    pub already_on_top: bool,
    /// Acción `ACTION_MAIN`.
    pub main: bool,
    /// Categoría `CATEGORY_HOME`.
    pub home: bool,
}

impl NewIntent {
    pub fn decode(b: &[u8]) -> Option<NewIntent> {
        match b {
            [1, bits] if bits & !7 == 0 => Some(NewIntent {
                already_on_top: bits & 1 != 0,
                main: bits & 2 != 0,
                home: bits & 4 != 0,
            }),
            _ => None,
        }
    }
}

/// Abre el selector de documentos (`ACTION_OPEN_DOCUMENT` con
/// `CATEGORY_OPENABLE`), como `rememberLauncherForActivityResult(OpenDocument())`
/// de Compose. Argumentos de [`open_document`]. Responde `Ok` si el selector
/// se abrió y `Unavailable` si no hay quien lo atienda.
///
/// El documento elegido no llega en la respuesta: llega por [`DOCUMENT`],
/// porque mientras el selector está delante la actividad puede recrearse y el
/// proceso morir. El anfitrión guarda la petición y entrega el resultado a la
/// suscripción que haya (o a la primera que se abra), como
/// `ActivityResultRegistry`.
pub const OPEN_DOCUMENT: &str = "unbound.document.open";

/// Fuente con el resultado de [`OPEN_DOCUMENT`], `[1, estado:u8, datos…]`;
/// lo decodifica [`Document::decode`].
pub const DOCUMENT: &str = "unbound.document.result";

/// Argumentos de [`OPEN_DOCUMENT`]: `1 límite:u32`. El anfitrión lee como
/// mucho `limit` bytes del documento elegido.
pub fn open_document(limit: u32) -> Vec<u8> {
    let mut v = vec![1];
    v.extend_from_slice(&limit.to_le_bytes());
    v
}

/// Resultado de [`OPEN_DOCUMENT`] (`Documents.java`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Document {
    /// Contenido entero, como mucho el límite pedido.
    Read(Vec<u8>),
    /// El selector se cerró sin documento (`null` en Compose).
    Cancelled,
    /// El documento tiene más bytes que el límite.
    TooLarge,
    /// No se pudo abrir ni leer (permiso, proveedor caído, E/S).
    Unreadable,
}

impl Document {
    pub fn decode(b: &[u8]) -> Option<Document> {
        match b {
            [1, 0, data @ ..] => Some(Document::Read(data.to_vec())),
            [1, 1] => Some(Document::Cancelled),
            [1, 2] => Some(Document::TooLarge),
            [1, 3] => Some(Document::Unreadable),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mismos bytes que `DocumentsTest.java`.
    #[test]
    fn document_layout_matches_documents_java() {
        assert_eq!(open_document(65536), [1, 0, 0, 1, 0]);
        assert_eq!(Document::decode(&[1, 1]), Some(Document::Cancelled));
        assert_eq!(Document::decode(&[1, 0, 7]), Some(Document::Read(vec![7])));
        assert_eq!(Document::decode(&[1, 0]), Some(Document::Read(Vec::new())));
        assert_eq!(Document::decode(&[1, 2]), Some(Document::TooLarge));
        assert_eq!(Document::decode(&[1, 3]), Some(Document::Unreadable));
        assert_eq!(Document::decode(&[1, 1, 0]), None);
        assert_eq!(Document::decode(&[1, 4]), None);
        assert_eq!(Document::decode(&[2, 0]), None);
        assert_eq!(Document::decode(&[]), None);
    }

    /// Mismos bytes que lee `BuiltinActionsTest`.
    #[test]
    fn new_intent_signals_match_new_intents_java() {
        // NewIntentsTest.java: Inicio con el lanzador delante es 7.
        assert_eq!(
            NewIntent::decode(&[1, 7]),
            Some(NewIntent {
                already_on_top: true,
                main: true,
                home: true
            })
        );
        assert_eq!(
            NewIntent::decode(&[1, 6]).map(|i| i.already_on_top),
            Some(false)
        );
        assert_eq!(NewIntent::decode(&[1, 8]), None);
        assert_eq!(NewIntent::decode(&[2, 0]), None);
        assert_eq!(NewIntent::decode(&[1]), None);
    }

    #[test]
    fn argument_layout_matches_the_java_side() {
        assert_eq!(toast("Hola", true), b"\x01Hola");
        assert_eq!(toast("", false), b"\x00");
        assert_eq!(
            clipboard_copy("wg", "ñ"),
            b"\x02\x00\x00\x00wg\x02\x00\x00\x00\xc3\xb1"
        );
    }
}
