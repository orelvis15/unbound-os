package com.neomambi.unbound.uireader;

import android.accessibilityservice.AccessibilityService;
import android.view.accessibility.AccessibilityEvent;

/**
 * Como {@link ReaderService}, pero pide la exploración táctil igual que
 * TalkBack. Las vistas y Compose solo aceptan el foco de accesibilidad
 * ({@code ACTION_ACCESSIBILITY_FOCUS}) con ella activa. Mientras está activo,
 * un toque en la pantalla enfoca en lugar de pulsar: las pruebas pulsan con
 * {@code ACTION_CLICK}.
 */
public final class ExplorerService extends AccessibilityService {
    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {}

    @Override
    public void onInterrupt() {}
}
