package com.neomambi.unbound.tunnel.core;

/**
 * Primitivas de Java portadas a Rust (net/engine/src/jni_diag.rs, solo con
 * la característica {@code diagnostics}) para compararlas con las originales
 * en {@link PrimitivesDifferentialTest}. Usa la biblioteca que carga
 * {@link NativeCore}.
 */
final class NativeDiagnostics {

    private NativeDiagnostics() {}

    /** {@code new JSONObject(text).toString()}, o null si lanzaría JSONException. */
    static native String jsonToString(String text);

    /** {@code JSONObject.stringToValue}: "Clase|toString[|longValue|intValue|numberToString]". */
    static native String stringToValue(String s);

    /** Bits de {@code Double.valueOf(s)} en decimal, o null si NumberFormatException. */
    static native String parseDouble(String s);

    /** {@code line.trim().split("\\s+")} unido con U+0001. */
    static native String trimSplit(String line);

    /** Ida y vuelta de una cadena por la frontera JNI. */
    static native String echo(String s);

    static native String doubleToString(double d);

    /** {@code Integer.parseInt}/{@code Long.parseLong} en texto, o null si NumberFormatException. */
    static native String parseInteger(String s, int radix, boolean asLong);

    /** {@code Base64.getDecoder().decode(s)}, o null si IllegalArgumentException. */
    static native byte[] base64Decode(String s);

    /** {@code new String(b, UTF_8)}. */
    static native String utf8Decode(byte[] b);

    /** {@code Character.digit(c, radix)} para los 65536 valores de char. */
    static native int[] digits(int radix);

    /** Orden de iteración de un HashMap con estas claves, o null si alguna cubeta sería árbol. */
    static native int[] hashMapOrder(String[] keys);

    static native int hashCode(String s);

    static native long mathRound(double d);

    static native boolean equalsIgnoreCase(String s, String word);
}
