// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.graphics.Bitmap;
import android.graphics.Color;

import com.google.zxing.BarcodeFormat;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.EncodeHintType;
import com.google.zxing.MultiFormatReader;
import com.google.zxing.RGBLuminanceSource;
import com.google.zxing.Result;
import com.google.zxing.WriterException;
import com.google.zxing.common.BitMatrix;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeWriter;
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel;

import java.util.EnumMap;
import java.util.List;
import java.util.Map;

/** Tarjeta de contacto como QR, sin red ni servicios externos. */
final class Qr {
    private Qr() {}

    static Bitmap encode(String text, int size) {
        Map<EncodeHintType, Object> hints = new EnumMap<>(EncodeHintType.class);
        hints.put(EncodeHintType.ERROR_CORRECTION, ErrorCorrectionLevel.M);
        hints.put(EncodeHintType.MARGIN, 2);
        try {
            BitMatrix m = new QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size, hints);
            int[] px = new int[size * size];
            for (int y = 0; y < size; y++) {
                for (int x = 0; x < size; x++) {
                    px[y * size + x] = m.get(x, y) ? Color.BLACK : Color.WHITE;
                }
            }
            return Bitmap.createBitmap(px, size, size, Bitmap.Config.ARGB_8888);
        } catch (WriterException e) {
            return null;
        }
    }

    /** Lado máximo al decodificar: no agota la memoria en teléfonos de 2 GB. */
    static final int MAX_SIDE = 2000;

    /**
     * Imagen en memoria reducida a ≤ {@link #MAX_SIDE} px, como hace
     * MeshActivity con la elegida en el selector; {@code null} si es ilegible.
     */
    static Bitmap decodeImage(byte[] data) {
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

    /** Lee un QR de una imagen (captura o foto). Devuelve null si no hay. */
    static String decode(Bitmap bitmap) {
        int w = bitmap.getWidth();
        int h = bitmap.getHeight();
        int[] px = new int[w * h];
        bitmap.getPixels(px, 0, w, 0, 0, w, h);
        Map<DecodeHintType, Object> hints = new EnumMap<>(DecodeHintType.class);
        hints.put(DecodeHintType.POSSIBLE_FORMATS, List.of(BarcodeFormat.QR_CODE));
        hints.put(DecodeHintType.TRY_HARDER, Boolean.TRUE);
        try {
            Result r = new MultiFormatReader().decode(
                    new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(w, h, px))), hints);
            return r.getText();
        } catch (Exception e) {
            return null;
        }
    }
}
