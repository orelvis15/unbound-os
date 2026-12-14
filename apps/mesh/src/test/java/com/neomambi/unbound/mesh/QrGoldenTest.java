// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import com.google.zxing.WriterException;
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel;
import com.google.zxing.qrcode.encoder.ByteMatrix;
import com.google.zxing.qrcode.encoder.Encoder;
import com.google.zxing.qrcode.encoder.QRCode;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.junit.Test;

/**
 * Las matrices de referencia del codificador QR en Rust ({@code rust/qr},
 * port de ZXing 3.5.4) frente a ZXing real: para cada caso de
 * {@code rust/qr/tests/golden/zxing-matrices.txt},
 * {@code Encoder.encode(texto, nivel)} sin pistas debe dar la misma versión,
 * la misma máscara, el mismo modo y los mismos módulos, o fallar con
 * «Data too big» donde Rust devuelve {@code DataTooBig}. La prueba de Rust
 * ({@code tests/golden.rs}) exige que el archivo no cambie.
 *
 * <p>{@code Qr.java} usa {@code QRCodeWriter} con {@code ERROR_CORRECTION} y
 * {@code MARGIN}: esas pistas no llegan a cambiar nada en {@code Encoder}.
 */
public class QrGoldenTest {

    private static byte[] unhex(String s) {
        byte[] out = new byte[s.length() / 2];
        for (int i = 0; i < out.length; i++) {
            out[i] = (byte) Integer.parseInt(s.substring(2 * i, 2 * i + 2), 16);
        }
        return out;
    }

    @Test
    public void rustMatricesMatchZxing() throws Exception {
        Path path = Path.of(System.getProperty("unbound.qrGolden"));
        List<String> lines = Files.readAllLines(path, StandardCharsets.UTF_8);
        int codes = 0;
        int errors = 0;
        int i = 0;
        while (i < lines.size()) {
            String line = lines.get(i++);
            if (line.isEmpty() || line.startsWith("#")) {
                continue;
            }
            // El texto (hex) es el último campo y puede estar vacío.
            String[] f = line.split(" ", -1);
            ErrorCorrectionLevel level = ErrorCorrectionLevel.valueOf(f[1]);
            String content = new String(unhex(f[f.length - 1]), StandardCharsets.UTF_8);
            String what = "línea " + i + " (" + f[0] + " " + f[1] + ")";
            if (f[0].equals("qr")) {
                assertEquals(what, 7, f.length);
                QRCode code = Encoder.encode(content, level);
                assertEquals(what + ": versión",
                        Integer.parseInt(f[2]), code.getVersion().getVersionNumber());
                assertEquals(what + ": máscara", Integer.parseInt(f[3]), code.getMaskPattern());
                assertEquals(what + ": modo", f[4], code.getMode().name());
                int size = Integer.parseInt(f[5]);
                ByteMatrix m = code.getMatrix();
                assertEquals(what + ": ancho", size, m.getWidth());
                assertEquals(what + ": alto", size, m.getHeight());
                for (int y = 0; y < size; y++) {
                    StringBuilder row = new StringBuilder(size);
                    for (int x = 0; x < size; x++) {
                        row.append(m.get(x, y) == 1 ? '1' : '0');
                    }
                    assertEquals(what + ": fila " + y, lines.get(i++), row.toString());
                }
                codes++;
            } else if (f[0].equals("err")) {
                assertEquals(what, 4, f.length);
                assertEquals(what, "DataTooBig", f[2]);
                try {
                    Encoder.encode(content, level);
                    fail(what + ": ZXing lo codifica y Rust dice que no cabe");
                } catch (WriterException e) {
                    assertEquals(what, "Data too big", e.getMessage());
                }
                errors++;
            } else {
                fail(what + ": línea desconocida: " + line);
            }
        }
        assertTrue("sin casos en " + path, codes > 0);
        assertTrue("sin casos de error en " + path, errors > 0);
    }
}
