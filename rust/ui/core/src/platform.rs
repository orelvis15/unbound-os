//! Órdenes genéricas que ofrece todo anfitrión (`BuiltinActions.java`), para
//! [`crate::Ctx::call`]. Responden `Ok` vacío si se hicieron y `Unavailable`
//! si no.

/// `Toast.makeText(…).show()`.
pub const TOAST: &str = "unbound.toast";
/// `ClipboardManager.setPrimaryClip(ClipData.newPlainText(etiqueta, texto))`.
pub const CLIPBOARD_COPY: &str = "unbound.clipboard.copy";
/// Texto del portapapeles (`getPrimaryClip().getItemAt(0).getText()`), sin
/// argumentos. Responde lo que decodifica [`clipboard_text`]. Android 10 o
/// posterior solo lo da a la app que tiene el foco.
pub const CLIPBOARD_READ: &str = "unbound.clipboard.read";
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

/// Respuesta de [`CLIPBOARD_READ`]: `1 utf8` con texto, `0` sin él.
pub fn clipboard_text(b: &[u8]) -> Option<String> {
    match b.split_first()? {
        (1, t) => std::str::from_utf8(t).ok().map(str::to_string),
        _ => None,
    }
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

/// Argumentos de [`OPEN_DOCUMENT`] para un tipo MIME (`image/*`, por
/// ejemplo): `1 límite:u32 tipo:utf8`.
pub fn open_document_of(limit: u32, mime: &str) -> Vec<u8> {
    let mut v = open_document(limit);
    v.extend_from_slice(mime.as_bytes());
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

/// Abre una pantalla para recibir su resultado, como
/// `rememberLauncherForActivityResult(StartActivityForResult())`. La app no
/// da el `Intent`: elige por nombre uno de los que declara su actividad
/// (`UnboundActivity.launchers()`), así no puede abrir cualquier pantalla.
/// Argumentos de [`launch`]. Responde `Ok` vacío si se abrió y
/// `Unavailable` si el nombre no está declarado o nadie lo atiende.
///
/// El resultado llega por [`ACTIVITY_RESULT`], aunque la actividad se
/// recree o el proceso muera mientras la otra pantalla está delante
/// (`ActivityResults.java`).
pub const LAUNCH: &str = "unbound.activity.launch";
/// Fuente con el resultado de cada [`LAUNCH`]; lo decodifica
/// [`ActivityResult::decode`].
pub const ACTIVITY_RESULT: &str = "unbound.activity.result";

/// Argumentos de [`LAUNCH`]: `1 nombre:utf8`.
pub fn launch(name: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(1 + name.len());
    v.push(1);
    v.extend_from_slice(name.as_bytes());
    v
}

/// `Activity.RESULT_OK`.
pub const RESULT_OK: i32 = -1;
/// `Activity.RESULT_CANCELED`.
pub const RESULT_CANCELED: i32 = 0;

/// Resultado de una pantalla abierta con [`LAUNCH`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityResult {
    /// Nombre con que se abrió.
    pub name: String,
    /// `resultCode` de `onActivityResult` ([`RESULT_OK`], [`RESULT_CANCELED`]…).
    pub code: i32,
}

impl ActivityResult {
    /// `1 código:i32 nombre:utf8`.
    pub fn decode(b: &[u8]) -> Option<ActivityResult> {
        let (&[1, a, c, d, e], name) = b.split_first_chunk::<5>()? else {
            return None;
        };
        Some(ActivityResult {
            name: std::str::from_utf8(name).ok()?.to_string(),
            code: i32::from_le_bytes([a, c, d, e]),
        })
    }

    /// La pantalla terminó con `RESULT_OK`.
    pub fn ok(&self) -> bool {
        self.code == RESULT_OK
    }
}

/// Pide permisos de ejecución, como
/// `rememberLauncherForActivityResult(RequestMultiplePermissions())`.
/// Argumentos de [`request_permissions`]. Responde `Ok([1, 0])` si ya estaban
/// todos concedidos (sin abrir nada) y `Ok([1, 1])` si se preguntó al
/// sistema; ver [`PermissionRequest::decode`]. El resultado de una pregunta
/// llega por [`PERMISSION_RESULT`] aunque la actividad se recree o el
/// proceso muera.
pub const REQUEST_PERMISSIONS: &str = "unbound.permission.request";

/// Fuente con el resultado de cada pregunta de [`REQUEST_PERMISSIONS`]
/// (`onRequestPermissionsResult`); lo decodifica [`PermissionResult::decode`].
pub const PERMISSION_RESULT: &str = "unbound.permission.result";

/// Argumentos de [`REQUEST_PERMISSIONS`]: `1 n:u16 (largo:u16 utf8)*`.
pub fn request_permissions(names: &[&str]) -> Vec<u8> {
    let mut v = vec![1];
    v.extend_from_slice(&(names.len() as u16).to_le_bytes());
    for n in names {
        v.extend_from_slice(&(n.len() as u16).to_le_bytes());
        v.extend_from_slice(n.as_bytes());
    }
    v
}

/// Respuesta de [`REQUEST_PERMISSIONS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionRequest {
    /// Todos concedidos: no se preguntó y no llegará resultado.
    AlreadyGranted,
    /// Se preguntó al sistema: el resultado llegará por [`PERMISSION_RESULT`].
    Asked,
}

impl PermissionRequest {
    pub fn decode(b: &[u8]) -> Option<PermissionRequest> {
        match b {
            [1, 0] => Some(PermissionRequest::AlreadyGranted),
            [1, 1] => Some(PermissionRequest::Asked),
            _ => None,
        }
    }
}

/// Resultado de una pregunta: cada permiso y si quedó concedido. Vacío si el
/// sistema la interrumpió (por ejemplo, porque ya había otra en curso).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionResult(pub Vec<(String, bool)>);

impl PermissionResult {
    /// `1 n:u16 (concedido:u8 largo:u16 utf8)*`.
    pub fn decode(b: &[u8]) -> Option<PermissionResult> {
        let (&[1, a, c], mut rest) = b.split_first_chunk::<3>()? else {
            return None;
        };
        let n = u16::from_le_bytes([a, c]) as usize;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let (&[g, x, y], r) = rest.split_first_chunk::<3>()?;
            let len = u16::from_le_bytes([x, y]) as usize;
            if g > 1 || r.len() < len {
                return None;
            }
            out.push((std::str::from_utf8(&r[..len]).ok()?.to_string(), g == 1));
            rest = &r[len..];
        }
        rest.is_empty().then_some(PermissionResult(out))
    }
}

/// Fuente de textos que hace Android según el idioma y los ajustes
/// (`Formats.java`). Argumentos de [`formats`]; emite un texto por petición,
/// en el mismo orden ([`decode_formats`]), al suscribirse y cada vez que
/// cambian la hora, la zona, el idioma o el formato de 12 o 24 horas.
pub const FORMAT: &str = "unbound.format";

/// Qué texto pedir a [`FORMAT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// Hora del día de un instante en milisegundos
    /// (`DateFormat.getTimeFormat(context)`).
    Time(i64),
    /// Tamaño en bytes (`Formatter.formatShortFileSize(context, bytes)`).
    ShortFileSize(i64),
}

/// Argumentos de [`FORMAT`]: `1 n:u16 (tipo:u8 valor:i64)*`.
pub fn formats(requests: &[Format]) -> Vec<u8> {
    let mut v = Vec::with_capacity(3 + 9 * requests.len());
    v.push(1);
    v.extend_from_slice(&(requests.len() as u16).to_le_bytes());
    for r in requests {
        let (kind, value) = match *r {
            Format::Time(t) => (1u8, t),
            Format::ShortFileSize(b) => (2u8, b),
        };
        v.push(kind);
        v.extend_from_slice(&value.to_le_bytes());
    }
    v
}

/// Datos de [`FORMAT`]: `1 n:u16 (largo:u16 utf8)*`.
pub fn decode_formats(b: &[u8]) -> Option<Vec<String>> {
    let (&[1, a, c], mut rest) = b.split_first_chunk::<3>()? else {
        return None;
    };
    let n = u16::from_le_bytes([a, c]) as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let (&[x, y], r) = rest.split_first_chunk::<2>()?;
        let len = u16::from_le_bytes([x, y]) as usize;
        out.push(std::str::from_utf8(r.get(..len)?).ok()?.to_string());
        rest = &r[len..];
    }
    rest.is_empty().then_some(out)
}

/// Clave de [`crate::Ui::image`] para una imagen de un bit por punto que
/// compone la app (`MonoImage.java`): `mono:ANCHOxALTO:hex`, por filas, ocho
/// puntos por byte desde el bit alto, `true` oscuro. Se dibuja con todos los
/// puntos del mismo número entero de píxeles, centrada, como
/// `QRCodeWriter.renderResult` de ZXing.
pub fn mono_image(width: usize, height: usize, dark: impl Fn(usize, usize) -> bool) -> String {
    use std::fmt::Write;
    let total = width * height;
    let mut bytes = vec![0u8; total.div_ceil(8)];
    for y in 0..height {
        for x in 0..width {
            if dark(x, y) {
                let i = y * width + x;
                bytes[i / 8] |= 0x80 >> (i % 8);
            }
        }
    }
    let mut s = String::with_capacity(16 + 2 * bytes.len());
    let _ = write!(s, "mono:{width}x{height}:");
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mismos bytes que `PermissionsTest.java`.
    #[test]
    fn permission_layout_matches_permissions_java() {
        assert_eq!(
            request_permissions(&["a.B", "c"]),
            b"\x01\x02\x00\x03\x00a.B\x01\x00c"
        );
        assert_eq!(
            PermissionRequest::decode(&[1, 0]),
            Some(PermissionRequest::AlreadyGranted)
        );
        assert_eq!(
            PermissionRequest::decode(&[1, 1]),
            Some(PermissionRequest::Asked)
        );
        assert_eq!(PermissionRequest::decode(&[1, 2]), None);
        assert_eq!(
            PermissionResult::decode(b"\x01\x02\x00\x01\x03\x00a.B\x00\x01\x00c"),
            Some(PermissionResult(vec![
                ("a.B".to_string(), true),
                ("c".to_string(), false)
            ]))
        );
        assert_eq!(
            PermissionResult::decode(&[1, 0, 0]),
            Some(PermissionResult(Vec::new()))
        );
        assert_eq!(PermissionResult::decode(&[1, 1, 0, 1, 5, 0, b'a']), None);
        assert_eq!(PermissionResult::decode(&[1, 0, 0, 9]), None);
        assert_eq!(PermissionResult::decode(&[1, 1, 0, 2, 0, 0]), None);
    }

    /// Mismos bytes que `FormatsTest.java`.
    #[test]
    fn format_layout_matches_formats_java() {
        let a = formats(&[Format::Time(1), Format::ShortFileSize(-2)]);
        assert_eq!(a.len(), 3 + 18);
        assert_eq!(&a[..4], [1, 2, 0, 1]);
        assert_eq!(&a[4..12], 1i64.to_le_bytes());
        assert_eq!(a[12], 2);
        assert_eq!(&a[13..], (-2i64).to_le_bytes());
        assert_eq!(
            decode_formats(b"\x01\x02\x00\x04\x0013:05\x05\x002,1\xc2\xa0kB"),
            None,
            "el segundo largo no cuadra"
        );
        assert_eq!(
            decode_formats(b"\x01\x02\x00\x05\x0013:05\x05\x00\xc3\xb1 kB"),
            Some(vec!["13:05".to_string(), "ñ kB".to_string()])
        );
        assert_eq!(decode_formats(&[1, 0, 0]), Some(Vec::new()));
        assert_eq!(decode_formats(&[1, 1, 0, 3, 0, b'a']), None);
    }

    /// Mismo formato que lee `MonoImageTest.java`.
    #[test]
    fn mono_image_packs_rows_without_padding() {
        // 3×3 con la diagonal oscura: 100 010 001 → 1000 1000 1(000 0000).
        assert_eq!(mono_image(3, 3, |x, y| x == y), "mono:3x3:8880");
        assert_eq!(mono_image(8, 1, |x, _| x == 7), "mono:8x1:01");
    }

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

    /// Mismos bytes que `BuiltinActions.clipboardText`.
    #[test]
    fn launch_layout_matches_activity_results() {
        // ActivityResultsTest.launchArgumentsAreVersionAndName
        assert_eq!(launch("consent"), b"\x01consent");
        // ActivityResultsTest.resultIsCodeThenName
        let r = ActivityResult::decode(&[1, 0xff, 0xff, 0xff, 0xff, b'v', b'p', b'n']).unwrap();
        assert_eq!(
            r,
            ActivityResult {
                name: "vpn".into(),
                code: RESULT_OK
            }
        );
        assert!(r.ok());
        let r = ActivityResult::decode(&[1, 0, 0, 0, 0, b'v']).unwrap();
        assert_eq!(r.code, RESULT_CANCELED);
        assert!(!r.ok());
        assert_eq!(ActivityResult::decode(&[2, 0, 0, 0, 0, b'v']), None);
        assert_eq!(ActivityResult::decode(&[1, 0, 0, 0]), None);
        assert_eq!(ActivityResult::decode(&[1, 0, 0, 0, 0, 0xff]), None);
    }

    #[test]
    fn clipboard_text_layout_matches_builtin_actions() {
        assert_eq!(clipboard_text("\x01ñ".as_bytes()), Some("ñ".to_string()));
        assert_eq!(clipboard_text(b"\x01"), Some(String::new()));
        assert_eq!(clipboard_text(&[0]), None);
        assert_eq!(clipboard_text(&[]), None);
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
