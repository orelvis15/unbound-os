// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.content.Context;
import android.graphics.Bitmap;

/** Lo que las pantallas en Rust necesitan del paquete de la malla. */
public final class MeshScreens {

    private MeshScreens() {}

    /** {@link MeshService#start}: en primer plano solo si el sistema lo admitirá. */
    public static void startService(Context c) {
        MeshService.start(c);
    }

    /** Lado máximo al decodificar: no agota la memoria en teléfonos de 2 GB. */
    public static final int MAX_SIDE = 2000;

    /**
     * Imagen elegida en «Leer QR de una imagen», reducida a ≤ {@link #MAX_SIDE}
     * px, o {@code null} si es ilegible. El QR lo lee la pantalla en Rust
     * ({@code rust/qr}).
     */
    public static Bitmap decodeImage(byte[] data) {
        try {
            if (android.os.Build.VERSION.SDK_INT >= 28) {
                return android.graphics.ImageDecoder.decodeBitmap(
                        android.graphics.ImageDecoder.createSource(java.nio.ByteBuffer.wrap(data)),
                        (decoder, info, src) -> {
                            decoder.setAllocator(android.graphics.ImageDecoder.ALLOCATOR_SOFTWARE);
                            int max = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                            if (max > MAX_SIDE) {
                                decoder.setTargetSampleSize(max / MAX_SIDE + 1);
                            }
                        });
            }
            android.graphics.BitmapFactory.Options o = new android.graphics.BitmapFactory.Options();
            o.inJustDecodeBounds = true;
            android.graphics.BitmapFactory.decodeByteArray(data, 0, data.length, o);
            int max = Math.max(o.outWidth, o.outHeight);
            o = new android.graphics.BitmapFactory.Options();
            o.inSampleSize = max > MAX_SIDE ? max / MAX_SIDE + 1 : 1;
            return android.graphics.BitmapFactory.decodeByteArray(data, 0, data.length, o);
        } catch (java.io.IOException | RuntimeException e) {
            return null;
        }
    }
}
