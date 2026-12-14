package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Base64;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Prueba diferencial de las primitivas de Java que el puerto a Rust tuvo que
 * reproducir (vía {@link NativeDiagnostics}): {@code Character.digit},
 * {@code Integer.parseInt}/{@code Long.parseLong}, {@code trim}+{@code split},
 * {@code hashCode}, {@code equalsIgnoreCase}, {@code Math.round}, el
 * decodificador UTF-8 de {@code String}, {@code Base64}, {@code
 * Double.valueOf}/{@code Double.toString}, {@code JSONObject.stringToValue},
 * {@code new JSONObject(text).toString()}, el orden de un {@code HashMap} y la
 * ida y vuelta de cadenas por JNI.
 */
public class PrimitivesDifferentialTest {

    @BeforeClass
    public static void requireNative() {
        Impl.requireNative();
    }

    @Test
    public void characterDigitForAllChars() {
        for (int radix : new int[] {10, 16}) {
            int[] rust = NativeDiagnostics.digits(radix);
            for (int c = 0; c <= 0xffff; c++) {
                assertEquals("radix " + radix + " U+" + Integer.toHexString(c), Character.digit((char) c, radix), rust[c]);
            }
        }
    }

    private static String javaParse(String s, int radix, boolean asLong) {
        try {
            return asLong ? Long.toString(Long.parseLong(s, radix)) : Integer.toString(Integer.parseInt(s, radix));
        } catch (NumberFormatException e) {
            return null;
        }
    }

    @Test
    public void parseIntAndLong() {
        Random r = new Random(0x1A7);
        String alphabet = "+-0123456789abcdefABCDEF\u0663\uff10\uff21 x";
        for (int i = 0; i < 60_000; i++) {
            String s;
            if (r.nextInt(3) == 0) {
                s = r.nextBoolean() ? Long.toString(r.nextLong(), 16) : Integer.toString(r.nextInt());
                if (r.nextBoolean()) {
                    s = Fuzz.mutate(r, s);
                }
            } else {
                StringBuilder sb = new StringBuilder();
                int n = r.nextInt(22);
                for (int k = 0; k < n; k++) {
                    sb.append(alphabet.charAt(r.nextInt(alphabet.length())));
                }
                s = sb.toString();
            }
            for (int radix : new int[] {10, 16}) {
                for (boolean asLong : new boolean[] {false, true}) {
                    assertEquals(s + " radix " + radix, javaParse(s, radix, asLong),
                            NativeDiagnostics.parseInteger(s, radix, asLong));
                }
            }
        }
    }

    @Test
    public void trimSplitHashAndCase() {
        Random r = new Random(0x7215);
        String ws = " \t\n\u000b\f\r\u001c\u00a0\u2003\u3000\u0001";
        for (int i = 0; i < 30_000; i++) {
            StringBuilder sb = new StringBuilder();
            int n = r.nextInt(16);
            for (int k = 0; k < n; k++) {
                sb.append(r.nextInt(3) == 0 ? Fuzz.text(r, 3) : String.valueOf(ws.charAt(r.nextInt(ws.length()))));
            }
            String s = sb.toString();
            assertEquals(s, String.join("\u0001", s.trim().split("\\s+")), NativeDiagnostics.trimSplit(s));
            assertEquals(s, s.hashCode(), NativeDiagnostics.hashCode(s));
            assertEquals(s, s, NativeDiagnostics.echo(s));
            String word = Fuzz.pickOf(r, "true", "false", "null");
            String cand = r.nextBoolean() ? Fuzz.token(r) : variant(r, word);
            assertEquals(cand, cand.equalsIgnoreCase(word), NativeDiagnostics.equalsIgnoreCase(cand, word));
        }
    }

    private static String variant(Random r, String word) {
        StringBuilder sb = new StringBuilder();
        for (char c : word.toCharArray()) {
            switch (r.nextInt(6)) {
                case 0: sb.append(Character.toUpperCase(c)); break;
                case 1: sb.append(c == 's' ? '\u017f' : c == 'l' ? 'L' : c); break;
                case 2: sb.append(c == 'u' ? '\u00fc' : c == 'e' ? 'E' : c); break;
                default: sb.append(c); break;
            }
        }
        return sb.toString();
    }

    @Test
    public void mathRoundAndDoubles() {
        Random r = new Random(0xD0B1E);
        for (int i = 0; i < 100_000; i++) {
            double d;
            switch (r.nextInt(7)) {
                case 0: d = Double.longBitsToDouble(r.nextLong()); break;
                case 6:
                    // Pocos bits fraccionarios: valores en medio de dos decimales
                    // (desempate a la cifra par de Double.toString).
                    d = Math.scalb((double) ((1L << 52) | (r.nextLong() & ((1L << 52) - 1))), -r.nextInt(9));
                    break;
                case 1: d = r.nextInt(1 << 20) + 0.5; break;
                case 2: d = Math.nextUp(r.nextInt(100000) + 0.5) * (r.nextBoolean() ? 1 : -1); break;
                case 3: d = r.nextDouble() * Math.pow(10, r.nextInt(60) - 30); break;
                case 4: d = Fuzz.pickOf(r, 0.0, -0.0, Double.MIN_VALUE, Double.MAX_VALUE, Double.MIN_NORMAL,
                        Double.NaN, Double.POSITIVE_INFINITY, 1e23, 9007199254740993.0, 0.49999999999999994,
                        4.9E-324, 1.0E-5, 1.0E7, 9999999.999999998, 0.001, 0.0009999999999999998); break;
                default: d = (double) r.nextLong(); break;
            }
            assertEquals(Double.toString(d), Math.round(d), NativeDiagnostics.mathRound(d));
            assertEquals(Long.toHexString(Double.doubleToRawLongBits(d)), Double.toString(d),
                    NativeDiagnostics.doubleToString(d));
        }
    }

    private static String javaParseDouble(String s) {
        try {
            return Long.toString(Double.doubleToRawLongBits(Double.valueOf(s)));
        } catch (NumberFormatException e) {
            return null;
        }
    }

    @Test
    public void doubleValueOf() {
        Random r = new Random(0xF10A7);
        for (int i = 0; i < 100_000; i++) {
            String s = Fuzz.number(r);
            if (r.nextInt(4) == 0) {
                s = Fuzz.mutate(r, s);
            }
            if (r.nextInt(10) == 0) {
                s = Fuzz.pickOf(r, " ", "\t", "\u0000") + s + Fuzz.pickOf(r, " ", "\n", "d", "f", "");
            }
            assertEquals(s, javaParseDouble(s), NativeDiagnostics.parseDouble(s));
        }
    }

    @Test
    public void utf8DecodingAndBase64() {
        Random r = new Random(0x0B64);
        String alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        for (int i = 0; i < 60_000; i++) {
            byte[] b = Fuzz.utf8ish(r, 24);
            assertEquals(new String(b, StandardCharsets.UTF_8), NativeDiagnostics.utf8Decode(b));
            String s;
            if (r.nextInt(3) == 0) {
                byte[] raw = new byte[r.nextInt(40)];
                r.nextBytes(raw);
                s = Base64.getEncoder().encodeToString(raw);
                if (r.nextBoolean()) {
                    s = Fuzz.mutate(r, s);
                }
            } else {
                StringBuilder sb = new StringBuilder();
                int n = r.nextInt(14);
                for (int k = 0; k < n; k++) {
                    char c = r.nextInt(8) == 0 ? Fuzz.pickOf(r, '=', ' ', '\n', '-', '_', 'é', '\u0100')
                            : alphabet.charAt(r.nextInt(alphabet.length()));
                    sb.append(c);
                }
                s = sb.toString();
            }
            byte[] java;
            try {
                java = Base64.getDecoder().decode(s);
            } catch (IllegalArgumentException e) {
                java = null;
            }
            assertArrayEquals(s, java, NativeDiagnostics.base64Decode(s));
        }
    }

    /**
     * {@code JSONObject.stringToValue} por reflexión: al compilar manda la API
     * de android.jar, que no lo publica; al ejecutar en la JVM corre el
     * org.json de las pruebas (ver {@link #runtimeOrgJsonIsTheTestDependency}).
     */
    private static final Method STRING_TO_VALUE;

    static {
        try {
            STRING_TO_VALUE = JSONObject.class.getMethod("stringToValue", String.class);
        } catch (NoSuchMethodException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    @Test
    public void runtimeOrgJsonIsTheTestDependency() {
        // El oráculo es ConfigBundle con org.json 20250517, que es lo que
        // reproduce Rust; en el teléfono corre el org.json de Android.
        String where = String.valueOf(JSONObject.class.getProtectionDomain().getCodeSource().getLocation());
        org.junit.Assert.assertTrue(where, where.contains("json-20250517"));
    }

    private static String javaValue(String s) {
        Object v;
        try {
            v = STRING_TO_VALUE.invoke(null, s);
        } catch (ReflectiveOperationException e) {
            throw new AssertionError(e);
        }
        if (v == JSONObject.NULL) {
            return "Null|null";
        }
        String out = v.getClass().getSimpleName() + "|" + v;
        if (v instanceof Number) {
            Number n = (Number) v;
            try {
                // stringToValue nunca da números no finitos: numberToString no falla.
                out += "|" + n.longValue() + "|" + n.intValue() + "|" + JSONObject.numberToString(n);
            } catch (JSONException e) {
                throw new AssertionError(s, e);
            }
        }
        return out;
    }

    @Test
    public void stringToValue() {
        Random r = new Random(0x57A1);
        for (int i = 0; i < 100_000; i++) {
            String s = Fuzz.token(r);
            if (r.nextInt(5) == 0) {
                s = Fuzz.mutate(r, s);
            }
            if (s.isEmpty()) {
                continue;
            }
            assertEquals(s, javaValue(s), NativeDiagnostics.stringToValue(s));
        }
    }

    private static String javaJson(String text) {
        try {
            return new JSONObject(text).toString();
        } catch (JSONException e) {
            return null;
        }
    }

    @Test
    public void jsonParseAndToString() {
        Random r = new Random(0x15011);
        int parsed = 0;
        int cases = 60_000;
        for (int i = 0; i < cases; i++) {
            String text = Fuzz.json(r, 1 + r.nextInt(4));
            String java = javaJson(text);
            assertEquals(text, java, NativeDiagnostics.jsonToString(text));
            if (java != null) {
                parsed++;
            }
        }
        System.out.println("PrimitivesDifferentialTest: " + cases + " textos JSON, " + parsed + " válidos");
        org.junit.Assert.assertTrue("válidos: " + parsed, parsed > cases / 4);
    }

    @Test
    public void hashMapIterationOrder() {
        Random r = new Random(0x4A54);
        for (int i = 0; i < 20_000; i++) {
            LinkedHashSet<String> keys = new LinkedHashSet<>();
            int n = r.nextInt(i % 10 == 0 ? 120 : 20);
            for (int k = 0; k < n; k++) {
                keys.add(r.nextInt(4) == 0 ? collider(r) : Fuzz.key(r) + (r.nextBoolean() ? k : ""));
            }
            String[] arr = keys.toArray(new String[0]);
            int[] rust = NativeDiagnostics.hashMapOrder(arr);
            if (rust == null) {
                continue; // cubeta en árbol: Rust no reproduce el orden (diferencia documentada)
            }
            Map<String, Integer> m = new HashMap<>();
            for (int k = 0; k < arr.length; k++) {
                m.put(arr[k], k);
            }
            List<Integer> java = new ArrayList<>(m.values());
            int[] expected = java.stream().mapToInt(Integer::intValue).toArray();
            assertArrayEquals(String.join(",", arr), expected, rust);
        }
    }

    /** Cadenas con el mismo hashCode ("Aa" y "BB"). */
    private static String collider(Random r) {
        StringBuilder sb = new StringBuilder();
        int n = 1 + r.nextInt(3);
        for (int i = 0; i < n; i++) {
            sb.append(r.nextBoolean() ? "Aa" : "BB");
        }
        return sb.toString();
    }
}
