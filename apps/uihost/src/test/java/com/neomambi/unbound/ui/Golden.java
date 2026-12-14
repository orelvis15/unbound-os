package com.neomambi.unbound.ui;

import static org.junit.Assert.assertNotNull;

import java.io.BufferedReader;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** Lectura de los ficheros de referencia generados con las clases de androidx. */
final class Golden {

    private Golden() {}

    /** Líneas con datos, sin comentarios ({@code #} hasta el final) ni blancos, partidas por espacios. */
    static List<String[]> rows(String resource) throws Exception {
        InputStream in = Golden.class.getClassLoader().getResourceAsStream(resource);
        assertNotNull("falta " + resource, in);
        List<String[]> rows = new ArrayList<>();
        try (BufferedReader r = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                int hash = line.indexOf('#');
                String data = (hash >= 0 ? line.substring(0, hash) : line).trim();
                if (!data.isEmpty()) {
                    rows.add(data.split("\\s+"));
                }
            }
        }
        return rows;
    }

    /** Float desde sus bits IEEE en hexadecimal. */
    static float f(String hex) {
        return Float.intBitsToFloat(Integer.parseUnsignedInt(hex, 16));
    }

    /** Bits de un float como en el fichero ({@code floatToIntBits}, NaN canónico). */
    static String hex(float value) {
        return Integer.toHexString(Float.floatToIntBits(value));
    }
}
