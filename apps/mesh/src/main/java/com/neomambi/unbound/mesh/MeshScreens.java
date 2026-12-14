// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.content.Context;

/** Lo que las pantallas en Rust necesitan del paquete de la malla. */
public final class MeshScreens {

    private MeshScreens() {}

    /** {@link MeshService#start}: en primer plano solo si el sistema lo admitirá. */
    public static void startService(Context c) {
        MeshService.start(c);
    }

    /**
     * Imagen reducida como en «Leer QR de una imagen» ({@link Qr#decodeImage}),
     * o {@code null} si es ilegible. El QR lo lee la pantalla en Rust.
     */
    public static android.graphics.Bitmap decodeImage(byte[] image) {
        return Qr.decodeImage(image);
    }
}
