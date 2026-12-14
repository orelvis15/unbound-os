package com.neomambi.unbound.uireader;

import android.accessibilityservice.AccessibilityService;
import android.view.accessibility.AccessibilityEvent;

/**
 * Servicio de accesibilidad sin efectos que hace de lector de pantalla en las
 * pruebas. Con un servicio así activo las apps se comportan como con TalkBack
 * encendido: Compose solo emite los eventos semánticos detallados (cambio de
 * texto, regiones vivas) si hay alguno, y UiAutomation sola no cuenta. Los
 * eventos se recogen con {@code cmd events} del driver. Va en un APK aparte: `am instrument` reinicia el paquete del driver en cada orden y mataría el servicio.
 */
public final class ReaderService extends AccessibilityService {
    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {}

    @Override
    public void onInterrupt() {}
}
