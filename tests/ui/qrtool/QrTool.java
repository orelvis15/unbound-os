// SPDX-License-Identifier: GPL-3.0-or-later
// Herramienta de las pruebas de malla en el anfitrión, con ZXing 3.5.4 (la
// misma biblioteca que la app Java):
//   java -cp core-3.5.4.jar QrTool.java encode TEXTO SALIDA.png [LADO]
//   java -cp core-3.5.4.jar QrTool.java decode CAPTURA.png
// decode escribe el texto del QR o sale con código 1 si no hay ninguno.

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
        BufferedImage img = ImageIO.read(new File(args[1]));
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
