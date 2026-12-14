//! Órdenes genéricas que ofrece todo anfitrión (`BuiltinActions.java`), para
//! [`crate::Ctx::call`]. Responden `Ok` vacío si se hicieron y `Unavailable`
//! si no.

/// `Toast.makeText(…).show()`.
pub const TOAST: &str = "unbound.toast";
/// `ClipboardManager.setPrimaryClip(ClipData.newPlainText(etiqueta, texto))`.
pub const CLIPBOARD_COPY: &str = "unbound.clipboard.copy";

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Mismos bytes que lee `BuiltinActionsTest`.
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
