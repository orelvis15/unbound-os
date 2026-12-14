//! Números de Java tal como los crea y los usa org.json.
//!
//! `JSONObject.stringToNumber` convierte un literal sin comillas en
//! `Integer`, `Long`, `BigInteger`, `BigDecimal` o `Double` según su forma, y
//! el paquete firmado depende de esos tipos: `getLong` usa
//! `Number.longValue()`, `optInt` usa `intValue()` (que trunca un
//! `BigDecimal` como 1280.9 → 1280) y `optString` usa `toString()` (que
//! escribe `1E+2` para `1e2`). Aquí está cada uno con la semántica exacta de la
//! JDK 21: gramáticas de `new BigDecimal(String)`, `new BigInteger(String)` y
//! `Double.valueOf(String)` (también hexadecimal y con sufijo `d`/`f`), y
//! `toString()` de cada tipo, incluido el algoritmo de `Double.toString` de la
//! JDK 19+ (el decimal más corto, con al menos dos cifras si hace falta).

use unbound_policy::jlang::{digit, is_digit, parse_int, trim, utf16, JavaString};

/// Número de Java con el tipo que le daría org.json.
#[derive(Debug, Clone, PartialEq)]
pub enum JNumber {
    /// `java.lang.Integer`.
    Int(i32),
    /// `java.lang.Long`.
    Long(i64),
    /// `java.math.BigInteger` fuera del rango de `long`.
    BigInt(BigInt),
    /// `java.math.BigDecimal`.
    BigDec(BigDec),
    /// `java.lang.Double`.
    Double(f64),
}

/// Entero de precisión arbitraria: signo y cifras decimales ASCII sin ceros
/// a la izquierda (`"0"` para el cero).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigInt {
    negative: bool,
    digits: Vec<u8>,
}

/// Decimal de precisión arbitraria: `±digits × 10^-scale`, con las cifras
/// del valor sin escalar en ASCII y sin ceros a la izquierda (`"0"` para cero).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigDec {
    negative: bool,
    digits: Vec<u8>,
    scale: i32,
}

fn strip_leading_zeros(mut digits: Vec<u8>) -> Vec<u8> {
    let nz = digits
        .iter()
        .position(|&d| d != b'0')
        .unwrap_or(digits.len());
    if nz == digits.len() {
        return vec![b'0'];
    }
    digits.drain(..nz);
    digits
}

/// Valor módulo 2^64 de una cadena de cifras ASCII.
fn low_bits(digits: &[u8]) -> u64 {
    digits.iter().fold(0u64, |acc, &d| {
        acc.wrapping_mul(10).wrapping_add(u64::from(d - b'0'))
    })
}

impl BigInt {
    fn is_zero(&self) -> bool {
        self.digits == b"0"
    }

    /// `BigInteger.longValue()`: los 64 bits bajos en complemento a dos.
    fn long_value(&self) -> i64 {
        let m = low_bits(&self.digits);
        (if self.negative { m.wrapping_neg() } else { m }) as i64
    }

    fn to_java_string(&self) -> JavaString {
        let mut s = String::new();
        if self.negative && !self.is_zero() {
            s.push('-');
        }
        s.push_str(core::str::from_utf8(&self.digits).unwrap_or("0"));
        utf16(&s)
    }
}

impl BigDec {
    fn is_zero(&self) -> bool {
        self.digits == b"0"
    }

    /// Escala (cifras tras el punto; negativa con exponente positivo).
    pub fn scale(&self) -> i32 {
        self.scale
    }

    /// `BigDecimal.longValue()`: trunca hacia cero y toma los 64 bits bajos.
    fn long_value(&self) -> i64 {
        if self.is_zero() {
            return 0;
        }
        let truncated: u64 = if self.scale >= 0 {
            let keep = self.digits.len() as i64 - i64::from(self.scale);
            if keep <= 0 {
                return 0;
            }
            low_bits(&self.digits[..keep as usize])
        } else if self.scale <= -64 {
            // Múltiplo de 10^64 y por tanto de 2^64: los 64 bits bajos son 0.
            return 0;
        } else {
            let mut m = low_bits(&self.digits);
            for _ in 0..(-self.scale) {
                m = m.wrapping_mul(10);
            }
            m
        };
        (if self.negative {
            truncated.wrapping_neg()
        } else {
            truncated
        }) as i64
    }

    /// `BigDecimal.toString()` (`layoutChars(true)`).
    fn to_java_string(&self) -> JavaString {
        let coeff = core::str::from_utf8(&self.digits).unwrap_or("0");
        let mut buf = String::new();
        if self.negative && !self.is_zero() {
            buf.push('-');
        }
        if self.scale == 0 {
            buf.push_str(coeff);
            return utf16(&buf);
        }
        let coeff_len = coeff.len() as i64;
        let scale = i64::from(self.scale);
        let adjusted = -scale + (coeff_len - 1);
        if scale >= 0 && adjusted >= -6 {
            let pad = scale - coeff_len;
            if pad >= 0 {
                buf.push_str("0.");
                for _ in 0..pad {
                    buf.push('0');
                }
                buf.push_str(coeff);
            } else {
                let split = (-pad) as usize;
                buf.push_str(&coeff[..split]);
                buf.push('.');
                buf.push_str(&coeff[split..]);
            }
        } else {
            buf.push_str(&coeff[..1]);
            if coeff_len > 1 {
                buf.push('.');
                buf.push_str(&coeff[1..]);
            }
            if adjusted != 0 {
                buf.push('E');
                if adjusted > 0 {
                    buf.push('+');
                }
                buf.push_str(&adjusted.to_string());
            }
        }
        utf16(&buf)
    }
}

impl JNumber {
    /// `Number.longValue()`.
    pub fn long_value(&self) -> i64 {
        match self {
            JNumber::Int(v) => i64::from(*v),
            JNumber::Long(v) => *v,
            JNumber::BigInt(b) => b.long_value(),
            JNumber::BigDec(b) => b.long_value(),
            // Conversión de Java: satura y NaN → 0.
            JNumber::Double(d) => *d as i64,
        }
    }

    /// `Number.intValue()`.
    pub fn int_value(&self) -> i32 {
        match self {
            JNumber::Int(v) => *v,
            JNumber::Double(d) => *d as i32,
            // Integer de los 32 bits bajos del valor (de su longValue).
            other => other.long_value() as i32,
        }
    }

    /// `toString()` del tipo de Java.
    pub fn to_java_string(&self) -> JavaString {
        match self {
            JNumber::Int(v) => utf16(&v.to_string()),
            JNumber::Long(v) => utf16(&v.to_string()),
            JNumber::BigInt(b) => b.to_java_string(),
            JNumber::BigDec(b) => b.to_java_string(),
            JNumber::Double(d) => utf16(&java_double_to_string(*d)),
        }
    }

    /// Nombre de la clase de Java (para las pruebas de paridad).
    pub fn java_class(&self) -> &'static str {
        match self {
            JNumber::Int(_) => "Integer",
            JNumber::Long(_) => "Long",
            JNumber::BigInt(_) => "BigInteger",
            JNumber::BigDec(_) => "BigDecimal",
            JNumber::Double(_) => "Double",
        }
    }

    /// `JSONObject.numberIsFinite`.
    pub fn is_finite(&self) -> bool {
        match self {
            JNumber::Double(d) => d.is_finite(),
            _ => true,
        }
    }

    /// `JSONObject.numberToString`: `toString()` sin ceros finales tras el
    /// punto (y sin el punto si queda solo) cuando no hay exponente.
    pub fn number_to_string(&self) -> JavaString {
        let s = self.to_java_string();
        let has = |c: u8| s.contains(&u16::from(c));
        let dot = s.iter().position(|&c| c == u16::from(b'.'));
        if dot.is_some_and(|i| i > 0) && !has(b'e') && !has(b'E') {
            let mut s = s;
            while s.last() == Some(&u16::from(b'0')) {
                s.pop();
            }
            if s.last() == Some(&u16::from(b'.')) {
                s.pop();
            }
            return s;
        }
        s
    }
}

/// `new BigInteger(val)` (base 10). `None` = `NumberFormatException`.
pub fn parse_big_integer(val: &[u16]) -> Option<BigInt> {
    let minus = u16::from(b'-');
    let plus = u16::from(b'+');
    let last_minus = val.iter().rposition(|&c| c == minus);
    let last_plus = val.iter().rposition(|&c| c == plus);
    let mut cursor = 0;
    let mut negative = false;
    if let Some(i1) = last_minus {
        if i1 != 0 || last_plus.is_some() {
            return None;
        }
        negative = true;
        cursor = 1;
    } else if let Some(i2) = last_plus {
        if i2 != 0 {
            return None;
        }
        cursor = 1;
    }
    if cursor == val.len() {
        return None;
    }
    let mut digits = Vec::with_capacity(val.len() - cursor);
    for &c in &val[cursor..] {
        let d = digit(c, 10);
        if d < 0 {
            return None;
        }
        digits.push(b'0' + d as u8);
    }
    Some(BigInt {
        negative,
        digits: strip_leading_zeros(digits),
    })
}

/// `new BigDecimal(val)`. `None` = `NumberFormatException`.
pub fn parse_big_decimal(val: &[u16]) -> Option<BigDec> {
    let mut i = 0;
    let first = *val.first()?;
    let mut negative = false;
    if first == u16::from(b'-') {
        negative = true;
        i = 1;
    } else if first == u16::from(b'+') {
        i = 1;
    }
    let mut dot = false;
    let mut scl: i64 = 0;
    let mut digits: Vec<u8> = Vec::new();
    while i < val.len() {
        let c = val[i];
        if is_digit(c) {
            digits.push(b'0' + digit(c, 10) as u8);
            if dot {
                scl += 1;
            }
        } else if c == u16::from(b'.') {
            if dot {
                return None;
            }
            dot = true;
        } else if c == u16::from(b'e') || c == u16::from(b'E') {
            scl -= parse_exp(&val[i + 1..])?;
            break;
        } else {
            return None;
        }
        i += 1;
    }
    if digits.is_empty() {
        return None;
    }
    let scale = i32::try_from(scl).ok()?;
    Some(BigDec {
        negative,
        digits: strip_leading_zeros(digits),
        scale,
    })
}

/// `BigDecimal.parseExp` sobre lo que sigue a la `e`.
fn parse_exp(rest: &[u16]) -> Option<i64> {
    // La JDK lee el carácter tras la `e` antes de comprobar nada: si no hay,
    // el índice se sale del array y también es NumberFormatException.
    let mut k = 0;
    let mut c = *rest.get(k)?;
    let mut len = rest.len() as i64;
    let negexp = c == u16::from(b'-');
    if negexp || c == u16::from(b'+') {
        k += 1;
        c = *rest.get(k)?;
        len -= 1;
    }
    if len <= 0 {
        return None;
    }
    while len > 10 && digit(c, 10) == 0 {
        k += 1;
        c = *rest.get(k)?;
        len -= 1;
    }
    if len > 10 {
        return None;
    }
    let mut exp: i64 = 0;
    loop {
        let v = digit(c, 10);
        if v < 0 {
            return None;
        }
        exp = exp * 10 + i64::from(v);
        if len == 1 {
            break;
        }
        k += 1;
        c = *rest.get(k)?;
        len -= 1;
    }
    Some(if negexp { -exp } else { exp })
}

/// `JSONObject.isDecimalNotation`.
fn is_decimal_notation(val: &[u16]) -> bool {
    val.iter()
        .any(|&c| c == u16::from(b'.') || c == u16::from(b'e') || c == u16::from(b'E'))
        || val == utf16("-0").as_slice()
}

fn is_ascii_digit(c: u16) -> bool {
    (u16::from(b'0')..=u16::from(b'9')).contains(&c)
}

/// `JSONObject.stringToNumber(val)`. `None` = cualquier excepción.
pub fn string_to_number(val: &[u16]) -> Option<JNumber> {
    let initial = *val.first()?;
    let minus = u16::from(b'-');
    if !(is_ascii_digit(initial) || initial == minus) {
        return None;
    }
    if is_decimal_notation(val) {
        return match parse_big_decimal(val) {
            Some(bd) => {
                if initial == minus && bd.is_zero() {
                    Some(JNumber::Double(-0.0))
                } else {
                    Some(JNumber::BigDec(bd))
                }
            }
            None => {
                // «Hex floats» como 0x1.0P-1074 y sufijos d/f.
                let d = parse_java_double(val)?;
                if d.is_finite() {
                    Some(JNumber::Double(d))
                } else {
                    None
                }
            }
        };
    }
    // Bloquea 00, 01, -01... (ceros a la izquierda; solo cifras ASCII).
    if initial == u16::from(b'0') && val.len() > 1 {
        if is_ascii_digit(val[1]) {
            return None;
        }
    } else if initial == minus
        && val.len() > 2
        && val[1] == u16::from(b'0')
        && is_ascii_digit(val[2])
    {
        return None;
    }
    let bi = parse_big_integer(val)?;
    // Estrechamiento al tipo más pequeño, como org.json.
    if bi.digits.len() <= 19 {
        let m: i128 = core::str::from_utf8(&bi.digits).ok()?.parse().ok()?;
        let v = if bi.negative { -m } else { m };
        if let Ok(i) = i32::try_from(v) {
            return Some(JNumber::Int(i));
        }
        if let Ok(l) = i64::try_from(v) {
            return Some(JNumber::Long(l));
        }
    }
    Some(JNumber::BigInt(bi))
}

/// `Double.valueOf(s)` (`FloatingDecimal.readJavaFormatString`). `None` =
/// `NumberFormatException`.
pub fn parse_java_double(s: &[u16]) -> Option<f64> {
    let s = trim(s);
    let len = s.len();
    if len == 0 {
        return None;
    }
    let ch = |i: usize| s.get(i).copied();
    let mut i = 0;
    let mut negative = false;
    if s[0] == u16::from(b'-') {
        negative = true;
        i = 1;
    } else if s[0] == u16::from(b'+') {
        i = 1;
    }
    let c = ch(i)?;
    let sign = if negative { -1.0 } else { 1.0 };
    if c == u16::from(b'N') {
        return (s[i..] == *utf16("NaN")).then_some(f64::NAN);
    } else if c == u16::from(b'I') {
        return (s[i..] == *utf16("Infinity")).then_some(sign * f64::INFINITY);
    } else if c == u16::from(b'0')
        && len > i + 1
        && (s[i + 1] == u16::from(b'x') || s[i + 1] == u16::from(b'X'))
    {
        return parse_hex_double(s);
    }
    // Cifras decimales (solo ASCII), como la JDK.
    let mut digits: Vec<u8> = Vec::new();
    let mut dec_seen = false;
    let mut dec_pt: i64 = 0;
    let mut n_lead_zero: i64 = 0;
    let mut n_trail_zero: usize = 0;
    // Posición del punto relativa al comienzo de las cifras (sin signo).
    let digits_start = i;
    while i < len {
        let c = s[i];
        if c == u16::from(b'0') {
            n_lead_zero += 1;
        } else if c == u16::from(b'.') {
            if dec_seen {
                return None;
            }
            dec_pt = (i - digits_start) as i64;
            dec_seen = true;
        } else {
            break;
        }
        i += 1;
    }
    while i < len {
        let c = s[i];
        if (u16::from(b'1')..=u16::from(b'9')).contains(&c) {
            digits.push(c as u8);
            n_trail_zero = 0;
        } else if c == u16::from(b'0') {
            digits.push(b'0');
            n_trail_zero += 1;
        } else if c == u16::from(b'.') {
            if dec_seen {
                return None;
            }
            dec_pt = (i - digits_start) as i64;
            dec_seen = true;
        } else {
            break;
        }
        i += 1;
    }
    let n_digits = digits.len() - n_trail_zero;
    let is_zero = n_digits == 0;
    if is_zero && n_lead_zero == 0 {
        return None;
    }
    let mut dec_exp: i64 = if dec_seen {
        dec_pt - n_lead_zero
    } else {
        (n_digits + n_trail_zero) as i64
    };
    if i < len && (s[i] == u16::from(b'e') || s[i] == u16::from(b'E')) {
        i += 1;
        let mut exp_sign: i64 = 1;
        match ch(i)? {
            c if c == u16::from(b'-') => {
                exp_sign = -1;
                i += 1;
            }
            c if c == u16::from(b'+') => i += 1,
            _ => {}
        }
        let exp_at = i;
        let mut exp_val: i64 = 0;
        while i < len && is_ascii_digit(s[i]) {
            // Saturado: más allá de esto el resultado ya es 0 o infinito.
            exp_val = (exp_val * 10 + i64::from(s[i] - u16::from(b'0'))).min(1 << 40);
            i += 1;
        }
        if i == exp_at {
            return None;
        }
        dec_exp += exp_sign * exp_val;
    }
    if i < len
        && (i != len - 1
            || !matches!(
                s[i],
                0x66 /* f */ | 0x46 /* F */ | 0x64 /* d */ | 0x44 /* D */
            ))
    {
        return None;
    }
    if is_zero {
        return Some(sign * 0.0);
    }
    // Valor = 0.<cifras> × 10^dec_exp; el analizador de Rust redondea
    // correctamente, igual que FloatingDecimal.
    let mut text = String::with_capacity(n_digits + 24);
    text.push_str("0.");
    text.push_str(core::str::from_utf8(&digits[..n_digits]).ok()?);
    text.push('e');
    text.push_str(&dec_exp.to_string());
    let v: f64 = text.parse().ok()?;
    Some(sign * v)
}

fn hex_value(c: u16) -> Option<u64> {
    match c {
        0x30..=0x39 => Some(u64::from(c - 0x30)),
        0x41..=0x46 => Some(u64::from(c - 0x41 + 10)),
        0x61..=0x66 => Some(u64::from(c - 0x61 + 10)),
        _ => None,
    }
}

/// `FloatingDecimal.parseHexString`: la expresión regular
/// `([-+])?0[xX](((\p{XDigit}+)\.?)|((\p{XDigit}*)\.(\p{XDigit}+)))[pP]([-+])?(\p{Digit}+)[fFdD]?`
/// y el redondeo bit a bit de la JDK.
fn parse_hex_double(s: &[u16]) -> Option<f64> {
    let mut i = 0;
    let mut negative = false;
    if s[0] == u16::from(b'-') || s[0] == u16::from(b'+') {
        negative = s[0] == u16::from(b'-');
        i = 1;
    }
    if s.get(i) != Some(&u16::from(b'0')) || !matches!(s.get(i + 1), Some(0x78 | 0x58)) {
        return None;
    }
    i += 2;
    let left_start = i;
    while i < s.len() && hex_value(s[i]).is_some() {
        i += 1;
    }
    let left = &s[left_start..i];
    let mut right: &[u16] = &[];
    let mut has_dot = false;
    if s.get(i) == Some(&u16::from(b'.')) {
        has_dot = true;
        i += 1;
        let right_start = i;
        while i < s.len() && hex_value(s[i]).is_some() {
            i += 1;
        }
        right = &s[right_start..i];
    }
    // Rama 1: cifras+ y punto opcional; rama 2: cifras* '.' cifras+.
    let integer_only = !left.is_empty() && right.is_empty();
    if !integer_only && !(has_dot && !right.is_empty()) {
        return None;
    }
    if !matches!(s.get(i), Some(0x70 | 0x50)) {
        return None;
    }
    i += 1;
    let mut positive_exponent = true;
    if matches!(s.get(i), Some(0x2B | 0x2D)) {
        positive_exponent = s[i] == u16::from(b'+');
        i += 1;
    }
    let exp_start = i;
    while i < s.len() && is_ascii_digit(s[i]) {
        i += 1;
    }
    let exp_digits = &s[exp_start..i];
    if exp_digits.is_empty() {
        return None;
    }
    if i < s.len() {
        if i == s.len() - 1 && matches!(s[i], 0x66 | 0x46 | 0x64 | 0x44) {
            i += 1;
        } else {
            return None;
        }
    }
    debug_assert_eq!(i, s.len());

    let strip = |x: &[u16]| -> Vec<u16> {
        let nz = x
            .iter()
            .position(|&c| c != u16::from(b'0'))
            .unwrap_or(x.len());
        x[nz..].to_vec()
    };
    let (significand_string, left_digits, right_digits) = if integer_only {
        let g4 = strip(left);
        let n = g4.len() as i64;
        (g4, n, 0i64)
    } else {
        let g6 = strip(left);
        let n = g6.len() as i64;
        let mut all = g6;
        all.extend_from_slice(right);
        (strip(&all), n, right.len() as i64)
    };
    let signif_length = significand_string.len() as i64;
    let exponent_adjust: i64 = if left_digits >= 1 {
        4 * (left_digits - 1)
    } else {
        -4 * (right_digits - signif_length + 1)
    };
    let sign = if negative { -1.0 } else { 1.0 };
    if signif_length == 0 {
        return Some(sign * 0.0);
    }
    let Some(unsigned_raw_exponent) = parse_int(exp_digits, 10) else {
        return Some(if positive_exponent {
            sign * f64::INFINITY
        } else {
            sign * 0.0
        });
    };
    let raw_exponent = if positive_exponent { 1 } else { -1 } * i64::from(unsigned_raw_exponent);
    let mut exponent = raw_exponent + exponent_adjust;

    let hd = |k: usize| hex_value(significand_string[k]).unwrap_or(0);
    let mut round = false;
    let mut sticky = false;
    let mut significand: u64 = 0;
    let leading_digit = hd(0);
    let mut next_shift: i64;
    if leading_digit == 1 {
        significand |= leading_digit << 52;
        next_shift = 52 - 4;
    } else if leading_digit <= 3 {
        significand |= leading_digit << 51;
        next_shift = 52 - 5;
        exponent += 1;
    } else if leading_digit <= 7 {
        significand |= leading_digit << 50;
        next_shift = 52 - 6;
        exponent += 2;
    } else {
        significand |= leading_digit << 49;
        next_shift = 52 - 7;
        exponent += 3;
    }
    let mut k: usize = 1;
    while (k as i64) < signif_length && next_shift >= 0 {
        significand |= hd(k) << (next_shift as u32);
        next_shift -= 4;
        k += 1;
    }
    if (k as i64) < signif_length {
        let current = hd(k);
        match next_shift {
            -1 => {
                significand |= (current & 0xE) >> 1;
                round = (current & 0x1) != 0;
            }
            -2 => {
                significand |= (current & 0xC) >> 2;
                round = (current & 0x2) != 0;
                sticky = (current & 0x1) != 0;
            }
            -3 => {
                significand |= (current & 0x8) >> 3;
                round = (current & 0x4) != 0;
                sticky = (current & 0x3) != 0;
            }
            _ => {
                round = (current & 0x8) != 0;
                sticky = (current & 0x7) != 0;
            }
        }
        k += 1;
        while (k as i64) < signif_length && !sticky {
            sticky = hd(k) != 0;
            k += 1;
        }
    }
    const MAX_EXPONENT: i64 = 1023;
    const MIN_EXPONENT: i64 = -1022;
    const MIN_SUB_EXPONENT: i64 = -1074;
    const EXP_BIAS: i64 = 1023;
    const SIGNIF_BIT_MASK: u64 = (1 << 52) - 1;
    const EXP_BIT_MASK: u64 = 0x7FF0_0000_0000_0000;
    if exponent > MAX_EXPONENT {
        return Some(sign * f64::INFINITY);
    }
    if exponent >= MIN_EXPONENT {
        significand =
            (((exponent + EXP_BIAS) as u64) << 52 & EXP_BIT_MASK) | (SIGNIF_BIT_MASK & significand);
    } else {
        if exponent < MIN_SUB_EXPONENT - 1 {
            return Some(sign * 0.0);
        }
        sticky = sticky || round;
        let bits_discarded = (53 - (exponent - MIN_SUB_EXPONENT + 1)) as u32;
        round = (significand & (1u64 << (bits_discarded - 1))) != 0;
        if bits_discarded > 1 {
            let mask = !((!0u64) << (bits_discarded - 1));
            sticky = sticky || (significand & mask) != 0;
        }
        significand >>= bits_discarded;
        significand = ((((MIN_EXPONENT - 1) + EXP_BIAS) as u64) << 52 & EXP_BIT_MASK)
            | (SIGNIF_BIT_MASK & significand);
    }
    let least_zero = (significand & 1) == 0;
    if (least_zero && round && sticky) || (!least_zero && round) {
        significand += 1;
    }
    let v = f64::from_bits(significand);
    Some(if negative { -v } else { v })
}

/// `Double.toString(d)` de la JDK 19+.
///
/// Se elige el decimal más corto que redondea a `d` (el más cercano si hay
/// varios, y de los dos igual de cercanos el de última cifra par); si el más
/// corto tiene una sola cifra, el más cercano entre los de una o dos cifras.
/// Formato: `0.00ddd` para 10⁻³ ≤ |d| < 1, `ddd.ddd` hasta 10⁷ y notación
/// científica `d.dddE±n` (sin `+`) fuera de ese rango.
pub fn java_double_to_string(d: f64) -> String {
    if d.is_nan() {
        return "NaN".into();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if d == 0.0 {
        return if d.is_sign_negative() { "-0.0" } else { "0.0" }.into();
    }
    let (mut digits, mut exp) = sci_digits(&format!("{:e}", d.abs()));
    if digits.len() == 1 {
        // Con dos cifras puede haber un decimal más cercano (4.9E-324, 1.0E23).
        let (d2, e2) = sci_digits(&format!("{:.1e}", d.abs()));
        let candidate = format!("{}.{}e{}", &d2[..1], &d2[1..], e2);
        if candidate.parse::<f64>().ok() == Some(d.abs()) {
            digits = d2;
            exp = e2;
        }
    }
    let digits = tie_to_even(digits, exp, d.abs());
    let digits = digits.trim_end_matches('0').to_string();
    let digits = if digits.is_empty() {
        "0".to_string()
    } else {
        digits
    };
    let mut out = String::new();
    if d < 0.0 {
        out.push('-');
    }
    let n = digits.len() as i64;
    if (-3..0).contains(&exp) {
        out.push_str("0.");
        for _ in 0..(-exp - 1) {
            out.push('0');
        }
        out.push_str(&digits);
    } else if (0..7).contains(&exp) {
        let int_len = exp + 1;
        if n <= int_len {
            out.push_str(&digits);
            for _ in 0..(int_len - n) {
                out.push('0');
            }
            out.push_str(".0");
        } else {
            out.push_str(&digits[..int_len as usize]);
            out.push('.');
            out.push_str(&digits[int_len as usize..]);
        }
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        if n > 1 {
            out.push_str(&digits[1..]);
        } else {
            out.push('0');
        }
        out.push('E');
        out.push_str(&exp.to_string());
    }
    out
}

/// Cifras y exponente de un número en el formato `{:e}` de Rust
/// (`1.2345e-5` → `("12345", -5)`).
/// Desempate de `Double.toString`: si `v` cae justo en medio de dos decimales
/// de la longitud de `digits` (los dos redondean a `v`), Java elige el de
/// última cifra par y Rust (`{:e}`) el de arriba. Solo pasa con valores de
/// pocos bits fraccionarios, como 948759854986195.25 → `9.487598549861952E14`.
fn tie_to_even(digits: String, exp: i64, v: f64) -> String {
    let n = digits.len();
    if n < 2 {
        return digits;
    }
    let is_half = |tail: &str| tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0');
    // Filtro barato con 41 cifras; la confirmación usa la expansión exacta
    // (un double tiene como mucho 767 cifras significativas).
    let (rough, rough_exp) = sci_digits(&format!("{v:.40e}"));
    if rough_exp != exp || !is_half(&rough[n..]) {
        return digits;
    }
    let (exact, exact_exp) = sci_digits(&format!("{v:.800e}"));
    if exact_exp != exp || !is_half(&exact[n..]) {
        return digits;
    }
    let down = exact[..n].to_string();
    let Some(up) = increment_digits(&down) else {
        return digits;
    };
    let rounds_to_v = |s: &str| format!("{}.{}e{}", &s[..1], &s[1..], exp).parse::<f64>() == Ok(v);
    let even = |s: &str| {
        s.bytes()
            .last()
            .is_some_and(|b| (b - b'0').is_multiple_of(2))
    };
    match (rounds_to_v(&down), rounds_to_v(&up)) {
        (true, true) => {
            if even(&down) {
                down
            } else {
                up
            }
        }
        (true, false) => down,
        (false, true) => up,
        (false, false) => digits,
    }
}

/// Suma uno a la última cifra; `None` si el acarreo añade una cifra (99 → 100).
fn increment_digits(s: &str) -> Option<String> {
    let mut b = s.as_bytes().to_vec();
    for i in (0..b.len()).rev() {
        if b[i] == b'9' {
            b[i] = b'0';
        } else {
            b[i] += 1;
            return String::from_utf8(b).ok();
        }
    }
    None
}

fn sci_digits(s: &str) -> (String, i64) {
    let (mantissa, exp) = s.split_once('e').unwrap_or((s, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    (digits, exp.parse().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use unbound_policy::jlang::lossy;

    fn num(s: &str) -> Option<(String, String)> {
        string_to_number(&utf16(s))
            .map(|n| (n.java_class().to_string(), lossy(&n.to_java_string())))
    }

    fn n(class: &str, text: &str) -> Option<(String, String)> {
        Some((class.to_string(), text.to_string()))
    }

    #[test]
    fn string_to_number_types_and_text_match_java() {
        // Valores obtenidos con org.json 20250517 y la JDK 21.
        assert_eq!(num("1280"), n("Integer", "1280"));
        assert_eq!(num("-2147483648"), n("Integer", "-2147483648"));
        assert_eq!(num("2147483648"), n("Long", "2147483648"));
        assert_eq!(
            num("9223372036854775808"),
            n("BigInteger", "9223372036854775808")
        );
        assert_eq!(num("1e2"), n("BigDecimal", "1E+2"));
        assert_eq!(num("1.50"), n("BigDecimal", "1.50"));
        assert_eq!(num("0.0000001"), n("BigDecimal", "1E-7"));
        assert_eq!(num("0.000001"), n("BigDecimal", "0.000001"));
        assert_eq!(num("-0"), n("Double", "-0.0"));
        assert_eq!(num("-0.0e5"), n("Double", "-0.0"));
        assert_eq!(num("1.5f"), n("Double", "1.5"));
        assert_eq!(num("0x1.8p1"), n("Double", "3.0"));
        assert_eq!(num("1e-99999999999"), n("Double", "0.0"));
        assert_eq!(num("1e99999999999"), None);
        assert_eq!(num("1e2147483648"), n("BigDecimal", "1E+2147483648"));
        assert_eq!(num("01"), None);
        assert_eq!(num("-01"), None);
        assert_eq!(num("0x10"), None);
        assert_eq!(num("1\u{0663}"), n("Integer", "13"));
        assert_eq!(num("-"), None);
        assert_eq!(num("12a"), None);
    }

    #[test]
    fn long_and_int_values_truncate_like_java() {
        let v = |s: &str| string_to_number(&utf16(s)).unwrap();
        assert_eq!(v("1280.9").int_value(), 1280);
        assert_eq!(v("-1280.9").long_value(), -1280);
        assert_eq!(v("4294968576").int_value(), 1280);
        assert_eq!(v("18446744073709551617").long_value(), 1);
        assert_eq!(v("1e64").long_value(), 0);
        assert_eq!(v("1e19").long_value(), 10_000_000_000_000_000_000u64 as i64);
        assert_eq!(v("0x1.0p70").long_value(), i64::MAX);
    }

    #[test]
    fn double_to_string_matches_jdk() {
        let cases = [
            (1.0, "1.0"),
            (0.001, "0.001"),
            (0.0001, "1.0E-4"),
            (1e7, "1.0E7"),
            (9999999.0, "9999999.0"),
            (123.456, "123.456"),
            (f64::MIN_POSITIVE, "2.2250738585072014E-308"),
            (5e-324, "4.9E-324"),
            (1e23, "1.0E23"),
            (2e-323, "2.0E-323"),
            (-1.5e300, "-1.5E300"),
            (100.0, "100.0"),
            // Empates (valor exacto en medio de dos decimales): cifra par.
            (f64::from_bits(0x430af722f1119e9a), "9.487598549861952E14"),
            (f64::from_bits(0x4317f1909c4fba23), "1.6848819661001048E15"),
            (f64::from_bits(0x42ea22a87c7b8224), "2.2988926352488112E14"),
            (f64::from_bits(0x4304c5d368130f6a), "7.308764136330052E14"),
            (f64::from_bits(0x431a7ff35746346d), "1.8647581281190672E15"),
            (f64::from_bits(0x4319ab37b9a86fdb), "1.8062825610352548E15"),
            (f64::from_bits(0x430b5f0f78eb98d6), "9.630430536302348E14"),
            (f64::from_bits(0x42d629581b1e9f38), "9.746731057010888E13"),
            (f64::from_bits(0x4301a4975c551fb6), "6.207555750225828E14"),
            (
                -f64::from_bits(0x43178892127108bd),
                "-1.6560213550863832E15",
            ),
        ];
        for (d, s) in cases {
            assert_eq!(java_double_to_string(d), s, "{d:e}");
        }
    }

    #[test]
    fn hex_doubles_round_like_jdk() {
        let p = |s: &str| parse_java_double(&utf16(s));
        assert_eq!(p("0x1p-1074"), Some(5e-324));
        assert_eq!(p("0x1p-1075"), Some(0.0));
        assert_eq!(p("0x1.8p-1074"), Some(1e-323));
        assert_eq!(p("0x1.fffffffffffff8p0"), Some(2.0));
        assert_eq!(p("-0x.8p1"), Some(-1.0));
        assert_eq!(p("0x1.p1d"), Some(2.0));
        assert_eq!(p("0x.p1"), None);
        assert_eq!(p("0x1p99999999999"), Some(f64::INFINITY));
        assert_eq!(p("1.5e"), None);
        assert_eq!(p("Infinity"), Some(f64::INFINITY));
    }
}
