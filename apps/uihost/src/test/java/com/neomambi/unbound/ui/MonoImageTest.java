package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class MonoImageTest {

    /** Misma clave que {@code mono_image} en rust/ui/core. */
    @Test
    public void keyPacksRowsWithoutPadding() {
        MonoImage.State s = MonoImage.parse("3x3:8880");
        assertEquals(3, s.w);
        assertEquals(3, s.h);
        for (int y = 0; y < 3; y++) {
            for (int x = 0; x < 3; x++) {
                assertEquals(x == y, s.dark(x, y));
            }
        }
        MonoImage.State row = MonoImage.parse("8x1:01");
        assertTrue(row.dark(7, 0));
        assertFalse(row.dark(0, 0));
        assertNull("faltan bytes", MonoImage.parse("3x3:88"));
        assertNull("no hexadecimal", MonoImage.parse("3x3:88zz"));
        assertNull("sin alto", MonoImage.parse("3x:88"));
        assertNull("cero", MonoImage.parse("0x3:"));
    }

    /**
     * {@code QRCodeWriter.renderResult}: el mayor múltiplo entero y el resto
     * repartido a los lados (la mitad, por defecto, a la izquierda y arriba).
     */
    @Test
    public void placementIsZxingRenderResult() {
        // 720 px para 49 módulos: 14 px por módulo y 17 a cada lado.
        assertArrayEquals(new int[] {17, 17, 14}, MonoImage.placement(49, 49, 720, 720));
        // Más ancho que alto: centrado en horizontal.
        assertArrayEquals(new int[] {110, 0, 10}, MonoImage.placement(25, 25, 470, 250));
        // Más pequeño que la imagen: se dibuja a 1 px por módulo.
        assertArrayEquals(new int[] {0, 0, 1}, MonoImage.placement(49, 49, 30, 30));
    }
}
