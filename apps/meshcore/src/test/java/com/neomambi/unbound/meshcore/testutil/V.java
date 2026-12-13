// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.testutil;

import com.neomambi.unbound.meshcore.util.Hex;
import java.util.List;
import java.util.Map;

/** Accesos tipados a los mapas de MiniJson. */
public final class V {
    private V() {}

    @SuppressWarnings("unchecked")
    public static Map<String, Object> map(Object o) {
        return (Map<String, Object>) o;
    }

    @SuppressWarnings("unchecked")
    public static List<Object> list(Map<String, Object> m, String k) {
        return (List<Object>) m.get(k);
    }

    public static Map<String, Object> obj(Map<String, Object> m, String k) {
        return map(m.get(k));
    }

    public static String str(Map<String, Object> m, String k) {
        return (String) m.get(k);
    }

    public static byte[] hex(Map<String, Object> m, String k) {
        Object v = m.get(k);
        return v == null ? null : Hex.decode((String) v);
    }

    public static long num(Map<String, Object> m, String k) {
        return ((Number) m.get(k)).longValue();
    }

    public static boolean bool(Map<String, Object> m, String k) {
        return (Boolean) m.get(k);
    }
}
