package com.neomambi.unbound.ui;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/**
 * Cantidad de {@code ACTION_SCROLL_FORWARD}/{@code BACKWARD} para un
 * contenedor vertical, según performActionHelper de ui 1.13.0. Es una rama
 * privada de la delegación de accesibilidad que no se puede ejecutar sin una
 * vista de Compose, así que no hay referencia generada: los casos salen de
 * leer el código.
 */
public class AccessibilityScrollTest {

    @Test
    public void scrollsOneViewportEachWay() {
        assertEquals(1800f, AccessibilityScroll.verticalAmount(true, 1800f, false, 0f, 5000f), 0f);
        assertEquals(-1800f, AccessibilityScroll.verticalAmount(false, 1800f, false, 2400f, 5000f), 0f);
    }

    @Test
    public void reverseScrollingNegates() {
        assertEquals(-1800f, AccessibilityScroll.verticalAmount(true, 1800f, true, 2400f, 5000f), 0f);
        assertEquals(1800f, AccessibilityScroll.verticalAmount(false, 1800f, true, 2400f, 5000f), 0f);
    }

    @Test
    public void doesNothingAtTheEnds() {
        assertEquals(0f, AccessibilityScroll.verticalAmount(false, 1800f, false, 0f, 5000f), 0f);
        assertEquals(0f, AccessibilityScroll.verticalAmount(true, 1800f, false, 5000f, 5000f), 0f);
        assertEquals(0f, AccessibilityScroll.verticalAmount(true, 0f, false, 100f, 5000f), 0f);
        // Cerca del final se pide la ventana entera; el estado recorta.
        assertEquals(1800f, AccessibilityScroll.verticalAmount(true, 1800f, false, 4999f, 5000f), 0f);
    }
}
