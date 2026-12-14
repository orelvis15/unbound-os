package android.view;

/**
 * Sustituto de android.view.ViewConfiguration para ejecutar animation 1.13.0
 * en la JVM (scroll-golden.sh): {@code SplineBasedFloatDecayAnimationSpec}
 * lee el rozamiento de aquí al cargarse. Por omisión, el de AOSP
 * ({@code SCROLL_FRICTION = 0.015f}); otro con -Dunbound.scrollFriction.
 */
public class ViewConfiguration {
    public static float getScrollFriction() {
        return Float.parseFloat(System.getProperty("unbound.scrollFriction", "0.015"));
    }
}
