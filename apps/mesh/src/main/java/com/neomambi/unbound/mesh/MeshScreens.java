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

    /** Texto del QR de una imagen o {@code null}, como «Leer QR de una imagen». */
    public static String decodeQr(byte[] image) {
        android.graphics.Bitmap b = Qr.decodeImage(image);
        return b == null ? null : Qr.decode(b);
    }
}
