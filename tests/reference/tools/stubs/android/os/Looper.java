package android.os;

/**
 * Sustituto de android.os.Looper: runtime 1.13.0 pregunta por el hilo
 * principal al crear estado y, como con los stubs de android.jar, recibe una
 * excepción que ya trata (no hay hilo principal en la JVM).
 */
public final class Looper {
    private Looper() {}

    public static Looper getMainLooper() {
        throw new RuntimeException("Stub!");
    }

    public Thread getThread() {
        throw new RuntimeException("Stub!");
    }
}
