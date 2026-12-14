// SPDX-License-Identifier: GPL-3.0-or-later
// Herramienta de las pruebas de malla en el anfitrión, con ZXing 3.5.4 (la
// misma biblioteca que la app Java):
//   java -cp core-3.5.4.jar QrTool.java encode TEXTO SALIDA.png [LADO]
//   java -cp core-3.5.4.jar QrTool.java photo TEXTO SALIDA.jpg
//   java -cp core-3.5.4.jar QrTool.java decode CAPTURA.png [X Y ANCHO ALTO]
// photo simula una foto de la tarjeta en otra pantalla: el QR girado 17°, más
// pequeño que la imagen, sobre fondo gris con degradado y en JPEG con
// pérdidas. decode escribe el texto del QR o sale con código 1 si no hay
// ninguno.

import com.google.zxing.BarcodeFormat;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.EncodeHintType;
import com.google.zxing.MultiFormatReader;
import com.google.zxing.RGBLuminanceSource;
import com.google.zxing.common.BitMatrix;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeWriter;
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel;

import java.awt.image.BufferedImage;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import javax.imageio.ImageIO;

public class QrTool {
    public static void main(String[] args) throws Exception {
        if (args[0].equals("encode")) {
            int size = args.length > 3 ? Integer.parseInt(args[3]) : 720;
            Map<EncodeHintType, Object> hints = new EnumMap<>(EncodeHintType.class);
            hints.put(EncodeHintType.ERROR_CORRECTION, ErrorCorrectionLevel.M);
            hints.put(EncodeHintType.MARGIN, 2);
            BitMatrix m = new QRCodeWriter().encode(args[1], BarcodeFormat.QR_CODE, size, size, hints);
            BufferedImage img = new BufferedImage(size, size, BufferedImage.TYPE_INT_RGB);
            for (int y = 0; y < size; y++) {
                for (int x = 0; x < size; x++) {
                    img.setRGB(x, y, m.get(x, y) ? 0x000000 : 0xffffff);
                }
            }
            ImageIO.write(img, "png", new File(args[2]));
            return;
        }
        if (args[0].equals("photo")) {
            int qr = 420;
            Map<EncodeHintType, Object> hints = new EnumMap<>(EncodeHintType.class);
            hints.put(EncodeHintType.ERROR_CORRECTION, ErrorCorrectionLevel.M);
            hints.put(EncodeHintType.MARGIN, 2);
            BitMatrix m = new QRCodeWriter().encode(args[1], BarcodeFormat.QR_CODE, qr, qr, hints);
            BufferedImage code = new BufferedImage(qr, qr, BufferedImage.TYPE_INT_RGB);
            for (int y = 0; y < qr; y++) {
                for (int x = 0; x < qr; x++) {
                    code.setRGB(x, y, m.get(x, y) ? 0x202428 : 0xf2f0ea);
                }
            }
            int w = 1600;
            int h = 1200;
            BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_INT_RGB);
            java.awt.Graphics2D g = img.createGraphics();
            g.setPaint(new java.awt.GradientPaint(0, 0, new java.awt.Color(0x8a8f96), w, h, new java.awt.Color(0x5b6068)));
            g.fillRect(0, 0, w, h);
            g.setRenderingHint(java.awt.RenderingHints.KEY_INTERPOLATION,
                    java.awt.RenderingHints.VALUE_INTERPOLATION_BILINEAR);
            g.setRenderingHint(java.awt.RenderingHints.KEY_ANTIALIASING, java.awt.RenderingHints.VALUE_ANTIALIAS_ON);
            g.translate(w * 0.55, h * 0.48);
            g.rotate(Math.toRadians(17));
            g.drawImage(code, -qr / 2, -qr / 2, null);
            g.dispose();
            javax.imageio.ImageWriter jpg = ImageIO.getImageWritersByFormatName("jpeg").next();
            javax.imageio.ImageWriteParam p = jpg.getDefaultWriteParam();
            p.setCompressionMode(javax.imageio.ImageWriteParam.MODE_EXPLICIT);
            p.setCompressionQuality(0.7f);
            try (javax.imageio.stream.ImageOutputStream out = ImageIO.createImageOutputStream(new File(args[2]))) {
                jpg.setOutput(out);
                jpg.write(null, new javax.imageio.IIOImage(img, null, null), p);
            }
            return;
        }
        BufferedImage img = ImageIO.read(new File(args[1]));
        if (args.length > 5) {
            // Solo el recuadro del QR, como lo encuadra una cámara.
            img = img.getSubimage(Integer.parseInt(args[2]), Integer.parseInt(args[3]),
                    Integer.parseInt(args[4]), Integer.parseInt(args[5]));
        }
        int w = img.getWidth();
        int h = img.getHeight();
        int[] px = img.getRGB(0, 0, w, h, null, 0, w);
        Map<DecodeHintType, Object> hints = new EnumMap<>(DecodeHintType.class);
        hints.put(DecodeHintType.POSSIBLE_FORMATS, List.of(BarcodeFormat.QR_CODE));
        hints.put(DecodeHintType.TRY_HARDER, Boolean.TRUE);
        try {
            String text = new MultiFormatReader()
                    .decode(new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(w, h, px))), hints)
                    .getText();
            System.out.write(text.getBytes(StandardCharsets.UTF_8));
            System.out.flush();
        } catch (com.google.zxing.NotFoundException e) {
            System.exit(1);
        }
    }
}
