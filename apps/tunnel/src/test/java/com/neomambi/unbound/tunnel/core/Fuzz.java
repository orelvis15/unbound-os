package com.neomambi.unbound.tunnel.core;

import java.util.ArrayList;
import java.util.List;
import java.util.Random;

/**
 * Generadores deterministas (con semilla) para las pruebas diferenciales:
 * textos con los caracteres que más diferencias provocan entre
 * implementaciones (controles, sustitutos sueltos, cifras Unicode, espacios
 * raros...), números con todas las formas que acepta Java y JSON permisivo.
 */
final class Fuzz {

    private Fuzz() {}

    /** Caracteres "difíciles": cada uno ha roto algún puerto alguna vez. */
    static final char[] HARD = {
        '\0', '\t', '\n', '\r', '\u000b', '\f', '\u001f', ' ', '"', '\'', '\\', '/', '<', ':', ',', ';',
        '=', '#', '{', '}', '[', ']', '-', '+', '.', 'e', 'E', 'x', 'X', 'p', 'P', 'f', 'd',
        '\u007f', '\u0080', '\u009f', '\u00a0', '\u00e9', '\u00f1', '\u017f', '\u0130', '\u0131',
        '\u0660', '\u0663', '\u06f5', '\u0966', '\uff10', '\uff11', '\uff21', '\uff41', '\u2000',
        '\u2028', '\u2029', '\u20ac', '\u212a', '\u3000', '\ud800', '\udbff', '\udc00', '\udfff',
        '\ufeff', '\ufffd', '\uffff',
    };

    static int pick(Random r, int... options) {
        return options[r.nextInt(options.length)];
    }

    static <T> T pick(Random r, List<T> options) {
        return options.get(r.nextInt(options.size()));
    }

    @SafeVarargs
    static <T> T pickOf(Random r, T... options) {
        return options[r.nextInt(options.length)];
    }

    /** Cadena corta con mezcla de ASCII y caracteres difíciles. */
    static String text(Random r, int maxLen) {
        int n = r.nextInt(maxLen + 1);
        StringBuilder sb = new StringBuilder(n);
        for (int i = 0; i < n; i++) {
            int k = r.nextInt(10);
            if (k < 5) {
                sb.append((char) (' ' + r.nextInt(95)));
            } else if (k < 8) {
                sb.append(HARD[r.nextInt(HARD.length)]);
            } else if (k < 9) {
                sb.appendCodePoint(0x1f300 + r.nextInt(200));
            } else {
                sb.append((char) r.nextInt(0x10000));
            }
        }
        return sb.toString();
    }

    /** Cadena o null. */
    static String textOrNull(Random r, int maxLen) {
        return r.nextInt(8) == 0 ? null : text(r, maxLen);
    }

    /** Lista (o null) de cadenas (o null). */
    static List<String> list(Random r, int maxItems) {
        if (r.nextInt(10) == 0) {
            return null;
        }
        int n = r.nextInt(maxItems + 1);
        List<String> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            out.add(r.nextInt(10) == 0 ? null : text(r, 12));
        }
        return out;
    }

    /** Número decimal en cualquiera de las formas que acepta org.json o Java. */
    static String number(Random r) {
        switch (r.nextInt(14)) {
            case 0:
                return Long.toString(r.nextLong());
            case 1:
                return Integer.toString(r.nextInt());
            case 2:
                return Integer.toString(r.nextInt(3000));
            case 3:
                return r.nextInt(2000) + "." + r.nextInt(1000);
            case 4:
                return (r.nextBoolean() ? "-" : "") + r.nextInt(100) + (r.nextBoolean() ? "e" : "E")
                        + pickOf(r, "", "+", "-") + r.nextInt(40);
            case 5:
                return pickOf(r, "-0", "-0.0", "0.0", "00", "01", "-01", "0", "-", "1.", ".5", "1e", "1e+",
                        "1280.0", "1.28e3", "0x500", "1280f", "1280d", "1.5F", "0x1.8p1", "0x1p-1074",
                        "0x1.fffffffffffffp1023", "0X.8P1", "1e99999999999", "1e-99999999999",
                        "1e2147483648", "9223372036854775807", "9223372036854775808",
                        "-9223372036854775809", "18446744073709551617", "2147483648", "-2147483649",
                        "4294968576", "1360.9999", "1e64", "1e19", "-1e19", "0.000001", "0.0000001",
                        "123456789012345678901234567890", "1_000", "1,5", "NaN", "-Infinity", "Infinity");
            case 6: {
                StringBuilder sb = new StringBuilder();
                int n = 1 + r.nextInt(30);
                for (int i = 0; i < n; i++) {
                    sb.append((char) ('0' + r.nextInt(10)));
                }
                return sb.toString();
            }
            case 7:
                return "1" + pickOf(r, "\u0663", "\u0660", "\uff10", "\u06f5") + r.nextInt(10);
            case 8:
                return (r.nextBoolean() ? "-" : "") + "0x" + Long.toHexString(r.nextLong())
                        + (r.nextBoolean() ? "." + Integer.toHexString(r.nextInt()) : "")
                        + "p" + pickOf(r, "", "+", "-") + r.nextInt(1100) + pickOf(r, "", "d", "f", "D");
            case 9:
                return Double.toString(Double.longBitsToDouble(r.nextLong()));
            case 10:
                return r.nextInt(10) + "." + r.nextInt(1000000) + "e" + (r.nextInt(700) - 350);
            case 11: {
                String s = Double.toString(r.nextDouble() * Math.pow(10, r.nextInt(40) - 20));
                return r.nextBoolean() ? s.toLowerCase() : s;
            }
            case 12:
                return "-" + r.nextInt(5) + "." + r.nextInt(5) + "E" + pickOf(r, "", "+", "-", "0", "00000000000")
                        + r.nextInt(20);
            default:
                return pickOf(r, " 1", "1 ", "+1", "--1", "1e1e1", "1..2", "e5", "-e5", "0e0", "-0e-0",
                        "1.0E+2", "100.00", "1E2", "0.0E5", "5e-324", "4.9E-324", "1.7976931348623157E308",
                        "1.7976931348623159E308", "2.2250738585072011e-308");
        }
    }

    /** Token sin comillas (lo que org.json pasa a stringToValue). */
    static String token(Random r) {
        switch (r.nextInt(5)) {
            case 0:
                return pickOf(r, "true", "TRUE", "True", "false", "fALSE", "null", "NULL", "nuLL", "tru",
                        "fal\u017fe", "\u017f", "\u0130", "nul", "truee", "", " ", "x", "-x");
            case 1:
            case 2:
                return number(r);
            default:
                return text(r, 8);
        }
    }

    /** Clave de objeto. */
    static String key(Random r) {
        return r.nextInt(3) == 0 ? text(r, 6) : pickOf(r, "a", "b", "type", "mtu", "name", "x", "1", "1e2", "Aa", "BB");
    }

    /**
     * Texto parecido a JSON con las variantes que admite org.json y algunas
     * que no: comillas simples, valores sin comillas, separadores ';',
     * comas sobrantes, escapes raros, NUL, basura al final...
     */
    static String json(Random r, int depth) {
        StringBuilder sb = new StringBuilder();
        object(r, depth, sb);
        if (r.nextInt(6) == 0) {
            sb.append(pickOf(r, " basura", "}", ",", "\0", "\n", "]", " {\"x\":1}"));
        }
        return mutate(r, sb.toString());
    }

    private static void ws(Random r, StringBuilder sb) {
        if (r.nextInt(4) == 0) {
            sb.append(pickOf(r, " ", "\n", "\t", "\r\n", "  ", "\u000b", "\f", "\u0001", "\u00a0"));
        }
    }

    private static void object(Random r, int depth, StringBuilder sb) {
        sb.append('{');
        int n = r.nextInt(5);
        for (int i = 0; i < n; i++) {
            ws(r, sb);
            string(r, key(r), sb, true);
            ws(r, sb);
            sb.append(r.nextInt(40) == 0 ? "=" : ":");
            ws(r, sb);
            value(r, depth - 1, sb);
            ws(r, sb);
            if (i + 1 < n || r.nextInt(5) == 0) {
                sb.append(r.nextInt(8) == 0 ? ';' : ',');
            }
        }
        ws(r, sb);
        sb.append('}');
    }

    private static void array(Random r, int depth, StringBuilder sb) {
        sb.append('[');
        int n = r.nextInt(5);
        for (int i = 0; i < n; i++) {
            ws(r, sb);
            if (r.nextInt(8) != 0) {
                value(r, depth - 1, sb);
            }
            ws(r, sb);
            if (i + 1 < n || r.nextInt(5) == 0) {
                sb.append(',');
            }
        }
        sb.append(']');
    }

    private static void value(Random r, int depth, StringBuilder sb) {
        int k = r.nextInt(depth > 0 ? 7 : 5);
        switch (k) {
            case 0:
            case 1:
                string(r, text(r, 10), sb, false);
                break;
            case 2:
                sb.append(number(r));
                break;
            case 3:
                sb.append(token(r));
                break;
            case 4:
                sb.append(pickOf(r, "true", "false", "null"));
                break;
            case 5:
                object(r, depth, sb);
                break;
            default:
                array(r, depth, sb);
                break;
        }
    }

    /** Cadena entre comillas con escapes de todo tipo (o sin comillas). */
    static void string(Random r, String s, StringBuilder sb, boolean key) {
        int mode = r.nextInt(key ? 6 : 8);
        if (mode == 0) {
            sb.append(s.replaceAll("[\"'{}\\[\\],:;=#/\\\\\\s]", ""));
            return;
        }
        char q = mode == 1 ? '\'' : '"';
        sb.append(q);
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == q || c == '\\') {
                sb.append('\\').append(c);
            } else if (c == '\n' || c == '\r' || c == '\0') {
                sb.append(r.nextInt(10) == 0 ? String.valueOf(c) : String.format("\\u%04x", (int) c));
            } else if (r.nextInt(12) == 0) {
                sb.append(pickOf(r, String.format("\\u%04X", (int) c), String.format("\\u%04x", (int) c),
                        "\\/", "\\b", "\\t", "\\f", "\\'", "\\\"", "\\u+041", "\\u-001", "\\u00", "\\x41",
                        "\\u\u0663\u0663\u0663\u0663", "\\uFFFF", "\\uD800"));
            } else {
                sb.append(c);
            }
        }
        if (r.nextInt(30) != 0) {
            sb.append(q);
        }
    }

    /** Pequeñas mutaciones de texto (a veces ninguna). */
    static String mutate(Random r, String s) {
        if (s.isEmpty() || r.nextInt(3) != 0) {
            return s;
        }
        StringBuilder sb = new StringBuilder(s);
        int n = 1 + r.nextInt(3);
        for (int i = 0; i < n && sb.length() > 0; i++) {
            int at = r.nextInt(sb.length());
            switch (r.nextInt(3)) {
                case 0:
                    sb.deleteCharAt(at);
                    break;
                case 1:
                    sb.insert(at, HARD[r.nextInt(HARD.length)]);
                    break;
                default:
                    sb.setCharAt(at, HARD[r.nextInt(HARD.length)]);
                    break;
            }
        }
        return sb.toString();
    }

    /** Octetos al azar con preferencia por secuencias UTF-8 casi válidas. */
    static byte[] utf8ish(Random r, int maxLen) {
        int n = r.nextInt(maxLen + 1);
        byte[] b = new byte[n];
        for (int i = 0; i < n; i++) {
            int k = r.nextInt(6);
            if (k == 0) {
                b[i] = (byte) r.nextInt(256);
            } else if (k == 1) {
                b[i] = (byte) (0x80 | r.nextInt(64));
            } else if (k == 2) {
                b[i] = (byte) pick(r, 0xc0, 0xc1, 0xc2, 0xdf, 0xe0, 0xe1, 0xed, 0xef, 0xf0, 0xf4, 0xf5, 0xff);
            } else {
                b[i] = (byte) (' ' + r.nextInt(95));
            }
        }
        return b;
    }
}
