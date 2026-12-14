// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! JSON mínimo para la interfaz AIDL (sin dependencias), igual que `Json` de meshcore.

/// `"clave":"valor"` o `"clave":null`.
pub(crate) fn field(sb: &mut String, key: &str, value: Option<&str>) {
    quote(sb, key);
    sb.push(':');
    match value {
        None => sb.push_str("null"),
        Some(v) => quote(sb, v),
    }
}

pub(crate) fn quote(sb: &mut String, s: &str) {
    sb.push('"');
    for c in s.chars() {
        match c {
            '"' => sb.push_str("\\\""),
            '\\' => sb.push_str("\\\\"),
            '\n' => sb.push_str("\\n"),
            '\r' => sb.push_str("\\r"),
            '\t' => sb.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                sb.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => sb.push(c),
        }
    }
    sb.push('"');
}
