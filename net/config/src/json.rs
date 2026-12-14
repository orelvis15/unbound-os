//! Puerto de org.json (stleary, 20250517) en modo no estricto, el que usa
//! `ConfigBundle.java` en la JVM.
//!
//! org.json es permisivo y el paquete firmado se analiza con él, así que el
//! puerto reproduce cada rareza para aceptar y rechazar exactamente lo mismo:
//! comillas simples, valores sin comillas (`{tipo: x}`), `;` como separador,
//! comas finales, `[1,,2]` que cierra la lista en la segunda coma, el carácter
//! NUL tratado como fin de texto, claves duplicadas rechazadas, texto sobrante
//! tras el objeto ignorado y números con el tipo que les daría
//! `JSONObject.stringToValue` ([`crate::jnum`]). `toString()` sigue el orden
//! de iteración del `HashMap` de la JVM (lo necesita `optString` cuando el
//! valor es un objeto).
//!
//! Dos límites a propósito, más estrictos que Java (fallar cerrado):
//!
//! - más de [`MAX_DEPTH`] niveles de anidamiento es un error; en Java el
//!   límite depende de la pila (`StackOverflowError` → `JSONException`);
//! - `toString()` de un objeto cuyo `HashMap` habría convertido una cubeta en
//!   árbol (más de 8 claves con el mismo hash en una tabla de 64 o más) es un
//!   error: ese orden de iteración no se reproduce.
//!
//! El `org.json` de Android (libcore) difiere del de la JVM en algunos casos
//! (comentarios, claves duplicadas, `getString` de un número); ver
//! net/README.md.

use std::collections::HashMap;

use unbound_policy::jlang::{equals_ignore_case, hash_code, trim, utf16, JavaString};

use crate::jnum::{string_to_number, JNumber};

/// Anidamiento máximo de objetos y listas.
pub const MAX_DEPTH: usize = 512;

/// Error de análisis o de acceso (la `JSONException` de Java).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonError {
    /// Texto mal formado o valor del tipo equivocado.
    Syntax(&'static str),
    /// Más anidamiento que [`MAX_DEPTH`].
    TooDeep,
    /// `toString()` de un objeto con una cubeta convertida en árbol.
    UnsupportedOrder,
}

type Result<T> = core::result::Result<T, JsonError>;

/// Valor JSON con los tipos de org.json.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `JSONObject.NULL`.
    Null,
    /// `Boolean`.
    Bool(bool),
    /// `String`.
    Str(JavaString),
    /// `Integer`, `Long`, `BigInteger`, `BigDecimal` o `Double`.
    Num(JNumber),
    /// `JSONObject`.
    Object(JsonObject),
    /// `JSONArray`.
    Array(JsonArray),
}

impl Value {
    /// `toString()` del valor.
    pub fn to_java_string(&self) -> Result<JavaString> {
        Ok(match self {
            Value::Null => utf16("null"),
            Value::Bool(b) => utf16(if *b { "true" } else { "false" }),
            Value::Str(s) => s.clone(),
            Value::Num(n) => n.to_java_string(),
            Value::Object(o) => o.to_java_string()?,
            Value::Array(a) => a.to_java_string()?,
        })
    }

    /// `NULL.equals(v)`: `null` de JSON (las ausencias se tratan aparte).
    fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
}

/// `JSONObject`: entradas en orden de inserción más un índice por clave.
#[derive(Debug, Clone, Default)]
pub struct JsonObject {
    entries: Vec<(JavaString, Value)>,
    index: HashMap<JavaString, usize>,
}

impl PartialEq for JsonObject {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

/// `JSONArray`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JsonArray(pub Vec<Value>);

impl JsonObject {
    /// Objeto vacío.
    pub fn new() -> JsonObject {
        JsonObject::default()
    }

    /// `new JSONObject(String)`.
    pub fn parse(text: &[u16]) -> Result<JsonObject> {
        let mut x = Tokener::new(text);
        x.parse_object()
    }

    /// `put(key, value)`; `None` borra la clave, como `put(key, null)`.
    pub fn put(&mut self, key: &str, value: Option<Value>) {
        self.put_key(utf16(key), value);
    }

    fn put_key(&mut self, key: JavaString, value: Option<Value>) {
        match value {
            Some(v) => {
                if let Some(&i) = self.index.get(&key) {
                    self.entries[i].1 = v;
                } else {
                    self.index.insert(key.clone(), self.entries.len());
                    self.entries.push((key, v));
                }
            }
            None => {
                if let Some(i) = self.index.remove(&key) {
                    self.entries.remove(i);
                    for v in self.index.values_mut() {
                        if *v > i {
                            *v -= 1;
                        }
                    }
                }
            }
        }
    }

    /// Número de claves.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Sin claves.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `opt(key)`.
    pub fn opt(&self, key: &str) -> Option<&Value> {
        self.opt_key(&utf16(key))
    }

    fn opt_key(&self, key: &[u16]) -> Option<&Value> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    /// `get(key)`: error si no existe.
    pub fn get(&self, key: &str) -> Result<&Value> {
        self.opt(key).ok_or(JsonError::Syntax("clave ausente"))
    }

    /// `has(key)`.
    pub fn has(&self, key: &str) -> bool {
        self.opt(key).is_some()
    }

    /// `isNull(key)`: ausente o `null`.
    pub fn is_null(&self, key: &str) -> bool {
        self.opt(key).is_none_or(Value::is_null)
    }

    /// `getString(key)`: solo un `String`.
    pub fn get_string(&self, key: &str) -> Result<&[u16]> {
        match self.get(key)? {
            Value::Str(s) => Ok(s),
            _ => Err(JsonError::Syntax("no es una cadena")),
        }
    }

    /// `optString(key, default)`: ausente o `null` → `default`; cualquier
    /// otro valor, su `toString()`.
    pub fn opt_string(&self, key: &str, default: Option<&[u16]>) -> Result<Option<JavaString>> {
        match self.opt(key) {
            None | Some(Value::Null) => Ok(default.map(<[u16]>::to_vec)),
            Some(v) => v.to_java_string().map(Some),
        }
    }

    /// `literal.equals(optString(key))` para un literal que no empieza por
    /// `{` ni `[`: el `toString()` de un objeto o una lista nunca puede ser
    /// igual, así que no hace falta construirlo.
    pub fn opt_string_equals(&self, key: &str, literal: &str) -> Result<bool> {
        debug_assert!(!literal.starts_with(['{', '[']));
        match self.opt(key) {
            None | Some(Value::Null) => Ok(literal.is_empty()),
            Some(Value::Str(s)) => Ok(s.iter().copied().eq(literal.encode_utf16())),
            Some(Value::Object(_)) | Some(Value::Array(_)) => Ok(false),
            Some(v) => Ok(v
                .to_java_string()?
                .iter()
                .copied()
                .eq(literal.encode_utf16())),
        }
    }

    /// `getLong(key)`.
    pub fn get_long(&self, key: &str) -> Result<i64> {
        match self.get(key)? {
            Value::Num(n) => Ok(n.long_value()),
            Value::Str(s) => {
                unbound_policy::jlang::parse_long(s, 10).ok_or(JsonError::Syntax("no es un long"))
            }
            // `Long.parseLong` de "true", "null", "{...}" o "[...]" siempre falla.
            _ => Err(JsonError::Syntax("no es un long")),
        }
    }

    /// `optInt(key, default)` (vía `optNumber`).
    pub fn opt_int(&self, key: &str, default: i32) -> i32 {
        match self.opt(key) {
            None | Some(Value::Null) => default,
            Some(Value::Num(n)) => n.int_value(),
            Some(Value::Str(s)) => string_to_number(s).map_or(default, |n| n.int_value()),
            // "true", "false", "{...}" y "[...]" no son números.
            Some(_) => default,
        }
    }

    /// `optBoolean(key, default)`.
    pub fn opt_boolean(&self, key: &str, default: bool) -> bool {
        match self.opt(key) {
            None | Some(Value::Null) => default,
            Some(Value::Bool(b)) => *b,
            Some(Value::Str(s)) if equals_ignore_case(s, "false") => false,
            Some(Value::Str(s)) if equals_ignore_case(s, "true") => true,
            Some(_) => default,
        }
    }

    /// `optJSONObject(key)`.
    pub fn opt_object(&self, key: &str) -> Option<&JsonObject> {
        match self.opt(key) {
            Some(Value::Object(o)) => Some(o),
            _ => None,
        }
    }

    /// `optJSONArray(key)`.
    pub fn opt_array(&self, key: &str) -> Option<&JsonArray> {
        match self.opt(key) {
            Some(Value::Array(a)) => Some(a),
            _ => None,
        }
    }

    /// `getJSONArray(key)`.
    pub fn get_array(&self, key: &str) -> Result<&JsonArray> {
        match self.get(key)? {
            Value::Array(a) => Ok(a),
            _ => Err(JsonError::Syntax("no es una lista")),
        }
    }

    /// `toString()`: JSON compacto con las claves en el orden de iteración
    /// del `HashMap` de la JVM.
    pub fn to_java_string(&self) -> Result<JavaString> {
        let mut out = Vec::new();
        self.write(&mut out)?;
        Ok(out)
    }

    fn write(&self, out: &mut JavaString) -> Result<()> {
        let keys: Vec<&[u16]> = self.entries.iter().map(|(k, _)| k.as_slice()).collect();
        let order = java_hashmap_order(&keys).ok_or(JsonError::UnsupportedOrder)?;
        out.push(u16::from(b'{'));
        for (n, i) in order.into_iter().enumerate() {
            if n > 0 {
                out.push(u16::from(b','));
            }
            let (k, v) = &self.entries[i];
            quote(k, out);
            out.push(u16::from(b':'));
            write_value(v, out)?;
        }
        out.push(u16::from(b'}'));
        Ok(())
    }
}

impl JsonArray {
    /// `length()`.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Sin elementos.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `getString(i)`: solo un `String`.
    pub fn get_string(&self, i: usize) -> Result<&[u16]> {
        match self.0.get(i) {
            Some(Value::Str(s)) => Ok(s),
            _ => Err(JsonError::Syntax("no es una cadena")),
        }
    }

    /// `getJSONObject(i)`.
    pub fn get_object(&self, i: usize) -> Result<&JsonObject> {
        match self.0.get(i) {
            Some(Value::Object(o)) => Ok(o),
            _ => Err(JsonError::Syntax("no es un objeto")),
        }
    }

    /// `toString()`.
    pub fn to_java_string(&self) -> Result<JavaString> {
        let mut out = Vec::new();
        self.write(&mut out)?;
        Ok(out)
    }

    fn write(&self, out: &mut JavaString) -> Result<()> {
        out.push(u16::from(b'['));
        for (n, v) in self.0.iter().enumerate() {
            if n > 0 {
                out.push(u16::from(b','));
            }
            write_value(v, out)?;
        }
        out.push(u16::from(b']'));
        Ok(())
    }
}

/// `JSONObject.writeValue` con sangría 0.
fn write_value(v: &Value, out: &mut JavaString) -> Result<()> {
    match v {
        Value::Null => out.extend(utf16("null")),
        Value::Bool(b) => out.extend(utf16(if *b { "true" } else { "false" })),
        Value::Str(s) => quote(s, out),
        Value::Num(n) => {
            let s = n.number_to_string();
            if matches_number_pattern(&s) {
                out.extend_from_slice(&s);
            } else {
                quote(&s, out);
            }
        }
        Value::Object(o) => o.write(out)?,
        Value::Array(a) => a.write(out)?,
    }
    Ok(())
}

/// `NUMBER_PATTERN`: `-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?` completo.
fn matches_number_pattern(s: &[u16]) -> bool {
    let d = |c: u16| (0x30..=0x39).contains(&c);
    let mut i = 0;
    if s.get(i) == Some(&u16::from(b'-')) {
        i += 1;
    }
    match s.get(i) {
        Some(&0x30) => i += 1,
        Some(&c) if (0x31..=0x39).contains(&c) => {
            while i < s.len() && d(s[i]) {
                i += 1;
            }
        }
        _ => return false,
    }
    if s.get(i) == Some(&u16::from(b'.')) {
        i += 1;
        let start = i;
        while i < s.len() && d(s[i]) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    if matches!(s.get(i), Some(0x65 | 0x45)) {
        i += 1;
        if matches!(s.get(i), Some(0x2B | 0x2D)) {
            i += 1;
        }
        let start = i;
        while i < s.len() && d(s[i]) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == s.len()
}

/// `JSONObject.quote(string)`.
pub fn quote(s: &[u16], out: &mut JavaString) {
    if s.is_empty() {
        out.extend(utf16("\"\""));
        return;
    }
    out.push(u16::from(b'"'));
    let mut c: u16 = 0;
    for &ch in s {
        let b = c;
        c = ch;
        match c {
            0x5C | 0x22 => {
                out.push(u16::from(b'\\'));
                out.push(c);
            }
            0x2F => {
                if b == u16::from(b'<') {
                    out.push(u16::from(b'\\'));
                }
                out.push(c);
            }
            0x08 => out.extend(utf16("\\b")),
            0x09 => out.extend(utf16("\\t")),
            0x0A => out.extend(utf16("\\n")),
            0x0C => out.extend(utf16("\\f")),
            0x0D => out.extend(utf16("\\r")),
            _ => {
                if c < 0x20 || (0x80..0xA0).contains(&c) || (0x2000..0x2100).contains(&c) {
                    out.extend(utf16(&format!("\\u{:04x}", c)));
                } else {
                    out.push(c);
                }
            }
        }
    }
    out.push(u16::from(b'"'));
}

/// Orden de iteración de un `java.util.HashMap` creado con `new HashMap<>()`
/// al insertar `keys` (distintas) en este orden: cubetas por índice y, dentro
/// de cada una, orden de inserción. Simula las ampliaciones de la tabla,
/// también las que provoca `treeifyBin` con tablas de menos de 64 cubetas.
/// `None` si alguna cubeta se habría convertido en árbol.
pub fn java_hashmap_order(keys: &[&[u16]]) -> Option<Vec<usize>> {
    let hashes: Vec<u32> = keys
        .iter()
        .map(|k| {
            let h = hash_code(k) as u32;
            h ^ (h >> 16)
        })
        .collect();
    let mut cap: usize = 16;
    let mut threshold: usize = 12;
    let mut bins: Vec<Vec<usize>> = vec![Vec::new(); cap];
    let resize = |bins: &mut Vec<Vec<usize>>, cap: &mut usize, threshold: &mut usize| {
        let order: Vec<usize> = bins.iter().flatten().copied().collect();
        *cap *= 2;
        *threshold *= 2;
        *bins = vec![Vec::new(); *cap];
        for i in order {
            bins[hashes[i] as usize & (*cap - 1)].push(i);
        }
    };
    for (i, &h) in hashes.iter().enumerate() {
        let idx = h as usize & (cap - 1);
        let before = bins[idx].len();
        bins[idx].push(i);
        // putVal: al añadir el noveno nodo de una cubeta, treeifyBin.
        if before >= 8 {
            if cap < 64 {
                resize(&mut bins, &mut cap, &mut threshold);
            } else {
                return None;
            }
        }
        if i + 1 > threshold {
            resize(&mut bins, &mut cap, &mut threshold);
        }
    }
    Some(bins.into_iter().flatten().collect())
}

/// `JSONTokener` sobre un `StringReader`, con su estado exacto: el NUL se lee
/// como fin de texto pero la lectura sigue después; `back()` solo deshace un
/// carácter y deja de estar en el final.
struct Tokener<'a> {
    src: &'a [u16],
    pos: usize,
    eof: bool,
    index: i64,
    previous: u16,
    use_previous: bool,
    depth: usize,
}

const STOP_CHARS: &str = ",:]}/\\\"[{;=#";

impl<'a> Tokener<'a> {
    fn new(src: &'a [u16]) -> Tokener<'a> {
        Tokener {
            src,
            pos: 0,
            eof: false,
            index: 0,
            previous: 0,
            use_previous: false,
            depth: 0,
        }
    }

    fn back(&mut self) -> Result<()> {
        if self.use_previous || self.index <= 0 {
            return Err(JsonError::Syntax("no se puede retroceder dos veces"));
        }
        self.index -= 1;
        self.use_previous = true;
        self.eof = false;
        Ok(())
    }

    fn end(&self) -> bool {
        self.eof && !self.use_previous
    }

    fn next(&mut self) -> u16 {
        let c: u16 = if self.use_previous {
            self.use_previous = false;
            self.previous
        } else if self.pos < self.src.len() {
            self.pos += 1;
            self.src[self.pos - 1]
        } else {
            0
        };
        if c == 0 {
            self.eof = true;
            return 0;
        }
        self.index += 1;
        self.previous = c;
        c
    }

    fn next_n(&mut self, n: usize) -> Result<JavaString> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.next());
            if self.end() {
                return Err(JsonError::Syntax("fin de texto inesperado"));
            }
        }
        Ok(out)
    }

    fn next_clean(&mut self) -> u16 {
        loop {
            let c = self.next();
            if c == 0 || c > u16::from(b' ') {
                return c;
            }
        }
    }

    fn next_string(&mut self, quote: u16) -> Result<JavaString> {
        let mut sb = Vec::new();
        loop {
            let c = self.next();
            match c {
                0 | 0x0A | 0x0D => return Err(JsonError::Syntax("cadena sin terminar")),
                0x5C => {
                    let e = self.next();
                    match e {
                        0x62 => sb.push(0x08),
                        0x74 => sb.push(0x09),
                        0x6E => sb.push(0x0A),
                        0x66 => sb.push(0x0C),
                        0x72 => sb.push(0x0D),
                        0x75 => {
                            let hex = self.next_n(4)?;
                            // (char) Integer.parseInt(next, 16): signo y dígitos Unicode valen.
                            let v = unbound_policy::jlang::parse_int(&hex, 16)
                                .ok_or(JsonError::Syntax("escape \\u no válido"))?;
                            sb.push(v as u16);
                        }
                        0x22 | 0x27 | 0x5C | 0x2F => sb.push(e),
                        _ => return Err(JsonError::Syntax("escape no válido")),
                    }
                }
                _ => {
                    if c == quote {
                        return Ok(sb);
                    }
                    sb.push(c);
                }
            }
        }
    }

    fn next_value(&mut self) -> Result<Value> {
        let c = self.next_clean();
        match c {
            0x7B => {
                self.back()?;
                Ok(Value::Object(self.parse_object()?))
            }
            0x5B => {
                self.back()?;
                Ok(Value::Array(self.parse_array()?))
            }
            _ => self.next_simple_value(c),
        }
    }

    fn next_simple_value(&mut self, mut c: u16) -> Result<Value> {
        if c == u16::from(b'"') || c == u16::from(b'\'') {
            return Ok(Value::Str(self.next_string(c)?));
        }
        let mut sb = Vec::new();
        while c >= u16::from(b' ') && !STOP_CHARS.encode_utf16().any(|s| s == c) {
            sb.push(c);
            c = self.next();
        }
        if !self.eof {
            self.back()?;
        }
        let s = trim(&sb);
        if s.is_empty() {
            return Err(JsonError::Syntax("falta un valor"));
        }
        Ok(string_to_value(s))
    }

    fn enter(&mut self) -> Result<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(JsonError::TooDeep);
        }
        Ok(())
    }

    fn parse_object(&mut self) -> Result<JsonObject> {
        self.enter()?;
        let r = self.parse_object_inner();
        self.depth -= 1;
        r
    }

    fn parse_object_inner(&mut self) -> Result<JsonObject> {
        let mut o = JsonObject::new();
        if self.next_clean() != u16::from(b'{') {
            return Err(JsonError::Syntax("un objeto empieza por {"));
        }
        loop {
            let c = self.next_clean();
            let key = match c {
                0 => return Err(JsonError::Syntax("un objeto termina en }")),
                0x7D => return Ok(o),
                _ => self.next_simple_value(c)?.to_java_string()?,
            };
            if self.next_clean() != u16::from(b':') {
                return Err(JsonError::Syntax("falta : tras la clave"));
            }
            if o.opt_key(&key).is_some() {
                return Err(JsonError::Syntax("clave duplicada"));
            }
            let value = self.next_value()?;
            if let Value::Num(n) = &value {
                if !n.is_finite() {
                    return Err(JsonError::Syntax("número no finito"));
                }
            }
            o.put_key(key, Some(value));
            match self.next_clean() {
                0x3B | 0x2C => {
                    if self.next_clean() == u16::from(b'}') {
                        return Ok(o);
                    }
                    if self.end() {
                        return Err(JsonError::Syntax("un objeto termina en }"));
                    }
                    self.back()?;
                }
                0x7D => return Ok(o),
                _ => return Err(JsonError::Syntax("se esperaba , o }")),
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonArray> {
        self.enter()?;
        let r = self.parse_array_inner();
        self.depth -= 1;
        r
    }

    fn parse_array_inner(&mut self) -> Result<JsonArray> {
        let mut a = Vec::new();
        if self.next_clean() != u16::from(b'[') {
            return Err(JsonError::Syntax("una lista empieza por ["));
        }
        let mut next_char = self.next_clean();
        if next_char == 0 {
            return Err(JsonError::Syntax("se esperaba , o ]"));
        }
        if next_char != u16::from(b']') {
            self.back()?;
            loop {
                if self.next_clean() == u16::from(b',') {
                    self.back()?;
                    a.push(Value::Null);
                } else {
                    self.back()?;
                    a.push(self.next_value()?);
                }
                match self.next_clean() {
                    0 => return Err(JsonError::Syntax("se esperaba , o ]")),
                    0x2C => {
                        next_char = self.next_clean();
                        if next_char == 0 {
                            return Err(JsonError::Syntax("se esperaba , o ]"));
                        }
                        // `]` tras la coma cierra; una segunda coma también.
                        if next_char == u16::from(b']') || next_char == u16::from(b',') {
                            return Ok(JsonArray(a));
                        }
                        self.back()?;
                    }
                    0x5D => return Ok(JsonArray(a)),
                    _ => return Err(JsonError::Syntax("se esperaba , o ]")),
                }
            }
        }
        Ok(JsonArray(a))
    }
}

/// `JSONObject.stringToValue(string)` para un texto ya recortado y no vacío.
pub fn string_to_value(s: &[u16]) -> Value {
    if s.is_empty() {
        return Value::Str(Vec::new());
    }
    if equals_ignore_case(s, "true") {
        return Value::Bool(true);
    }
    if equals_ignore_case(s, "false") {
        return Value::Bool(false);
    }
    if equals_ignore_case(s, "null") {
        return Value::Null;
    }
    let initial = s[0];
    if (0x30..=0x39).contains(&initial) || initial == u16::from(b'-') {
        if let Some(n) = string_to_number(s) {
            return Value::Num(n);
        }
    }
    Value::Str(s.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use unbound_policy::jlang::lossy;

    fn round(text: &str) -> core::result::Result<String, JsonError> {
        JsonObject::parse(&utf16(text))
            .and_then(|o| o.to_java_string())
            .map(|s| lossy(&s))
    }

    #[test]
    fn lenient_syntax_like_org_json() {
        // Salidas de `new JSONObject(text).toString()` con org.json 20250517.
        assert_eq!(round("{'a':1;b:x,}").unwrap(), r#"{"a":1,"b":"x"}"#);
        assert!(round(r#"{"a":[1,,2]}"#).is_err());
        assert_eq!(round(r#"{"a":[1,,,"b":2}"#).unwrap(), r#"{"a":[1],"b":2}"#);
        assert_eq!(round(r#"{"a":[,1]}"#).unwrap(), r#"{"a":[null,1]}"#);
        assert_eq!(round("{\"a\":1\u{0}}").unwrap(), r#"{"a":1}"#);
        assert!(round("{\"a\":1\u{0},\"b\":2}").is_err());
        assert_eq!(round(r#"{"a":1} basura"#).unwrap(), r#"{"a":1}"#);
        assert_eq!(
            round(r#"{"a":1,"a":2}"#),
            Err(JsonError::Syntax("clave duplicada"))
        );
        assert_eq!(
            round(r#"{1e2:1,"1E+2":2}"#),
            Err(JsonError::Syntax("clave duplicada"))
        );
        assert_eq!(round(r#"{"a":"\u+041"}"#).unwrap(), r#"{"a":"A"}"#);
        assert_eq!(
            round(r#"{"a":-0,"b":1.50,"c":1e2}"#).unwrap(),
            r#"{"a":-0,"b":1.5,"c":1E+2}"#
        );
        assert_eq!(
            round(r#"{"s":"</ \u0080"}"#).unwrap(),
            "{\"s\":\"<\\/\\u2028\\u0080\"}"
        );
        assert!(round("[1]").is_err());
        assert!(round("").is_err());
    }

    #[test]
    fn hashmap_order_matches_jvm() {
        // Salida de la JVM para un objeto construido con put() en este orden.
        let mut o = JsonObject::new();
        o.put("generation", Some(Value::Num(JNumber::Long(7))));
        o.put("mode", Some(Value::Str(utf16("TOR"))));
        o.put("mtu", Some(Value::Num(JNumber::Int(1280))));
        o.put("tun", Some(Value::Object(JsonObject::new())));
        o.put("low_memory", Some(Value::Bool(false)));
        o.put("state_dir", Some(Value::Str(utf16("/s"))));
        o.put("cache_dir", Some(Value::Str(utf16("/c"))));
        o.put("tor", Some(Value::Num(JNumber::Int(1))));
        assert_eq!(
            lossy(&o.to_java_string().unwrap()),
            r#"{"generation":7,"mode":"TOR","cache_dir":"/c","tor":1,"low_memory":false,"tun":{},"mtu":1280,"state_dir":"/s"}"#
        );
        o.put("cache_dir", None);
        assert!(!lossy(&o.to_java_string().unwrap()).contains("cache_dir"));
    }

    #[test]
    fn depth_limit_fails_closed() {
        let deep = format!(
            "{{\"a\":{}1{}}}",
            "[".repeat(MAX_DEPTH),
            "]".repeat(MAX_DEPTH)
        );
        assert_eq!(round(&deep), Err(JsonError::TooDeep));
        let ok = format!(
            "{{\"a\":{}1{}}}",
            "[".repeat(MAX_DEPTH - 1),
            "]".repeat(MAX_DEPTH - 1)
        );
        assert!(round(&ok).is_ok());
    }

    #[test]
    fn treeified_bucket_is_refused() {
        // "Aa" y "BB" tienen el mismo hash: 2^k cadenas con el mismo hash.
        let mut keys = vec![String::new()];
        for _ in 0..4 {
            keys = keys
                .iter()
                .flat_map(|k| [format!("{k}Aa"), format!("{k}BB")])
                .collect();
        }
        let refs: Vec<Vec<u16>> = keys.iter().map(|k| utf16(k)).collect();
        let slices: Vec<&[u16]> = refs.iter().map(Vec::as_slice).collect();
        assert!(java_hashmap_order(&slices[..10]).is_some());
        assert!(java_hashmap_order(&slices).is_none());
    }
}
