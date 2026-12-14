package com.neomambi.unbound.ui;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

import java.io.BufferedReader;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

/**
 * El port de la escala no lineal da los mismos bits que androidx
 * (FontScaleConverterFactory de ui-unit 1.13.0) para 17 escalas y 20 tamaños,
 * pedidos en el mismo orden, porque androidx guarda las tablas interpoladas y
 * las usa para las siguientes. Valores de referencia generados con
 * tests/reference/tools/fontscale-golden.sh.
 */
public class FontScalingTest {

    private static List<int[]> golden() throws Exception {
        InputStream in = FontScalingTest.class.getClassLoader().getResourceAsStream("fontscale-golden.txt");
        assertNotNull("falta fontscale-golden.txt", in);
        List<int[]> rows = new ArrayList<>();
        try (BufferedReader r = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                if (line.startsWith("#") || line.isBlank()) {
                    continue;
                }
                String[] f = line.split("#")[0].trim().split("\\s+");
                rows.add(new int[] {
                    Integer.parseInt(f[0]), Integer.parseInt(f[1]), Integer.parseInt(f[2]),
                    Integer.parseInt(f[3]), Integer.parseInt(f[4]),
                });
            }
        }
        return rows;
    }

    @Test
    public void matchesAndroidxBitForBit() throws Exception {
        List<int[]> rows = golden();
        assertEquals(340, rows.size());
        for (int[] row : rows) {
            float scale = Float.intBitsToFloat(row[0]);
            float sp = Float.intBitsToFloat(row[1]);
            String at = "escala " + scale + ", " + sp + " sp";
            assertEquals(at, row[4] == 1, FontScaling.nonLinearActive(scale));
            float dp = FontScaling.spToDp(sp, scale);
            assertEquals(at + " → dp", Float.intBitsToFloat(row[2]), dp, 0f);
            assertEquals(at + " → dp (bits)", row[2], Float.floatToIntBits(dp));
            float back = FontScaling.dpToSp(dp, scale);
            assertEquals(at + " → dp → sp (bits)", row[3], Float.floatToIntBits(back));
        }
    }

    @Test
    public void largeTextGrowsLessThanSmallText() {
        float scale = 1.3f;
        float small = FontScaling.spToDp(14f, scale) / 14f;
        float large = FontScaling.spToDp(24f, scale) / 24f;
        assertTrue("14 sp crece " + small + ", 24 sp " + large, small > large);
        assertEquals(26.4f, FontScaling.spToDp(24f, scale), 0f);
        // Por debajo de 1,03 es lineal.
        assertEquals(24f * 1.02f, FontScaling.spToDp(24f, 1.02f), 0f);
    }
}
