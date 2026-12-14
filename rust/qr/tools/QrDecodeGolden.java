// SPDX-License-Identifier: Apache-2.0
//
// Resultados de referencia del lector QR de ZXing 3.5.4 para rust/qr
// (tests/decode_golden.rs).
//
// Para cada imagen, y cada giro exacto de 0, 90, 180 y 270 grados, ejecuta
// exactamente el lector de apps/mesh (Qr.java):
//
//   new MultiFormatReader().decode(new BinaryBitmap(new HybridBinarizer(
//       new RGBLuminanceSource(w, h, argb))), {POSSIBLE_FORMATS=[QR_CODE], TRY_HARDER})
//
// y anota el texto (UTF-8 en hexadecimal) o el fallo. MultiFormatReader
// convierte todos los fallos en NotFoundException; para anotar el motivo se
// llama también a QRCodeReader con las mismas pistas (es lo único que hace
// MultiFormatReader con ellas) y se exige que coincidan.
//
// Imágenes:
//  - las de caja negra de ZXing (core/src/test/resources/blackbox/qrcode-1 a
//    qrcode-6, Apache-2.0), leídas con javax.imageio y BufferedImage.getRGB, y
//    guardadas en PNG de grises con la luminancia (r + 2g + b) / 4 que calcula
//    RGBLuminanceSource (es lo único que el lector ve de ellas);
//  - sintéticas: las matrices de tests/golden/zxing-matrices.txt (las del
//    codificador de este crate), dibujadas con giros, perspectiva, escalas,
//    desenfoque, ruido, colores, transparencia, JPEG, poco contraste,
//    inversión, reflejo, recortes y daños; símbolos con flujos de bits hechos
//    a mano (ECI, kanji, hanzi, FNC1, anexión estructurada, errores de
//    formato) y con Encoder.encode de ZXing con pistas; e imágenes sin código.
//    Se guardan en PNG de grises si son grises y opacas, y si no en RGBA.
//
// Uso (desde rust/qr, con el jar de ZXing core 3.5.4):
//
//   java -cp core-3.5.4.jar tools/QrDecodeGolden.java \
//       --blackbox <zxing>/core/src/test/resources/blackbox \
//       [--full <dir>] [--out tests/golden/decode]
//
// Escribe en --out (por defecto tests/golden/decode) expected.txt con todas
// las imágenes, e images/ con las sintéticas y un subconjunto de las de caja
// negra (SUBSET); con --full, todas las de caja negra en <dir> (para
// UNBOUND_QR_CORPUS=<dir>). tools/decode-corpus.sh lo hace todo.

import com.google.zxing.BarcodeFormat;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.EncodeHintType;
import com.google.zxing.MultiFormatReader;
import com.google.zxing.NotFoundException;
import com.google.zxing.ReaderException;
import com.google.zxing.RGBLuminanceSource;
import com.google.zxing.common.BitArray;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel;
import com.google.zxing.qrcode.decoder.Version;
import com.google.zxing.qrcode.encoder.ByteMatrix;
import com.google.zxing.qrcode.encoder.Encoder;

import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintWriter;
import java.lang.reflect.Method;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.TreeMap;
import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageWriteParam;
import javax.imageio.ImageWriter;
import javax.imageio.stream.MemoryCacheImageOutputStream;

public final class QrDecodeGolden {

  /** Imágenes de caja negra que se guardan en el repositorio (el resto, con --full). */
  static final Map<String, int[]> SUBSET = new LinkedHashMap<>();

  static {
    // Elegidas para que haya lecturas y fallos de cada clase (y por tamaño).
    SUBSET.put("qrcode-1", new int[] {13, 17, 20});
    SUBSET.put("qrcode-2", new int[] {7, 9, 12, 16, 17, 24, 25, 28, 29, 33});
    SUBSET.put("qrcode-3", new int[] {1, 4, 7, 13, 16, 21, 22, 23, 26, 38});
    SUBSET.put("qrcode-4", new int[] {1, 4, 5, 9, 19, 20, 30, 31, 42});
    SUBSET.put("qrcode-5", new int[] {1, 5, 16, 17, 19});
    SUBSET.put("qrcode-6", new int[] {1, 7, 12, 13, 14});
  }

  static Path out = Paths.get("tests/golden/decode");
  static Path images;
  static final List<String> expected = new ArrayList<>();
  static final Map<String, Integer> stats = new TreeMap<>();
  static long committedBytes;
  static int syntheticCount;

  public static void main(String[] args) throws Exception {
    Path blackbox = null;
    Path full = null;
    for (int i = 0; i < args.length; i++) {
      switch (args[i]) {
        case "--blackbox" -> blackbox = Paths.get(args[++i]);
        case "--full" -> full = Paths.get(args[++i]);
        case "--out" -> out = Paths.get(args[++i]);
        default -> throw new IllegalArgumentException("argumento desconocido: " + args[i]);
      }
    }
    if (blackbox == null) {
      throw new IllegalArgumentException("falta --blackbox <zxing>/core/src/test/resources/blackbox");
    }
    images = out.resolve("images");
    Files.createDirectories(images);
    try (var old = Files.list(images)) {
      for (Path p : (Iterable<Path>) old::iterator) {
        Files.delete(p);
      }
    }
    if (full != null) {
      Files.createDirectories(full);
    }

    blackbox(blackbox, full);
    synthetic(Paths.get("tests/golden/zxing-matrices.txt"));

    try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("expected.txt")))) {
      w.println("# Lector QR de ZXing 3.5.4 en la JVM (" + System.getProperty("java.vm.name") + " "
          + System.getProperty("java.version") + "): MultiFormatReader con POSSIBLE_FORMATS=[QR_CODE]");
      w.println("# y TRY_HARDER sobre HybridBinarizer(RGBLuminanceSource). Lo escribe");
      w.println("# rust/qr/tools/QrDecodeGolden.java; lo comprueba rust/qr/tests/decode_golden.rs.");
      w.println("#");
      w.println("# <imagen> <giro (x 90 grados, horario)> <ancho> <alto> <resultado>");
      w.println("# <resultado>: «text <texto en UTF-8, hex>» o la excepción de QRCodeReader");
      w.println("# (MultiFormatReader la convierte en NotFoundException).");
      for (String line : expected) {
        w.println(line);
      }
    }
    System.out.println(expected.size() + " lecturas, " + stats);
    System.out.println("sintéticas: " + syntheticCount + "; bytes en images/: " + committedBytes);
  }

  // ------------------------------------------------------------ lector

  static String hex(byte[] bytes) {
    StringBuilder sb = new StringBuilder();
    for (byte b : bytes) {
      sb.append(String.format(Locale.ROOT, "%02x", b & 0xFF));
    }
    return sb.toString();
  }

  static Map<DecodeHintType, Object> hints() {
    Map<DecodeHintType, Object> hints = new EnumMap<>(DecodeHintType.class);
    hints.put(DecodeHintType.POSSIBLE_FORMATS, List.of(BarcodeFormat.QR_CODE));
    hints.put(DecodeHintType.TRY_HARDER, Boolean.TRUE);
    return hints;
  }

  /** El lector de Qr.java, y el motivo del fallo según QRCodeReader. */
  static String decode(int w, int h, int[] argb) {
    String app;
    try {
      app = "text " + hex(new MultiFormatReader().decode(
          new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(w, h, argb))), hints())
          .getText().getBytes(StandardCharsets.UTF_8));
    } catch (NotFoundException e) {
      app = null;
    }
    String qr;
    try {
      qr = "text " + hex(new QRCodeReader().decode(
          new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(w, h, argb))), hints())
          .getText().getBytes(StandardCharsets.UTF_8));
    } catch (ReaderException e) {
      qr = e.getClass().getSimpleName();
    }
    if (app == null ? qr.startsWith("text ") : !app.equals(qr)) {
      throw new IllegalStateException("MultiFormatReader y QRCodeReader no coinciden: " + app + " / " + qr);
    }
    return qr;
  }

  /** Giro exacto de `r` cuartos de vuelta en sentido horario (el mismo que decode_golden.rs). */
  static int[] rotate(int[] px, int w, int h, int r) {
    int[] o = new int[px.length];
    int nw = (r % 2 == 0) ? w : h;
    int nh = (r % 2 == 0) ? h : w;
    for (int y = 0; y < nh; y++) {
      for (int x = 0; x < nw; x++) {
        int sx;
        int sy;
        switch (r) {
          case 0 -> { sx = x; sy = y; }
          case 1 -> { sx = y; sy = h - 1 - x; }
          case 2 -> { sx = w - 1 - x; sy = h - 1 - y; }
          default -> { sx = w - 1 - y; sy = x; }
        }
        o[y * nw + x] = px[sy * w + sx];
      }
    }
    return o;
  }

  static void record(String name, int w, int h, int[] argb) {
    for (int r = 0; r < 4; r++) {
      int[] px = rotate(argb, w, h, r);
      int nw = (r % 2 == 0) ? w : h;
      int nh = (r % 2 == 0) ? h : w;
      String result = decode(nw, nh, px);
      expected.add(name + " " + r + " " + nw + " " + nh + " " + result);
      stats.merge(result.startsWith("text ") ? "text" : result, 1, Integer::sum);
    }
  }

  static int luminance(int pixel) {
    int r = (pixel >> 16) & 0xff;
    int g2 = (pixel >> 7) & 0x1fe;
    int b = pixel & 0xff;
    return (r + g2 + b) / 4;
  }

  // ------------------------------------------------------------ PNG

  static byte[] grayPng(int w, int h, int[] lum) throws IOException {
    BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_BYTE_GRAY);
    img.getRaster().setSamples(0, 0, w, h, 0, lum);
    ByteArrayOutputStream bos = new ByteArrayOutputStream();
    ImageIO.write(img, "png", bos);
    byte[] png = bos.toByteArray();
    // Ida y vuelta: lo que se lee es exactamente lo que se escribió.
    BufferedImage back = ImageIO.read(new ByteArrayInputStream(png));
    int[] got = back.getRaster().getSamples(0, 0, w, h, 0, (int[]) null);
    if (back.getType() != BufferedImage.TYPE_BYTE_GRAY || !java.util.Arrays.equals(got, lum)) {
      throw new IllegalStateException("PNG de grises no reversible");
    }
    return png;
  }

  static byte[] argbPng(int w, int h, int[] argb) throws IOException {
    BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB);
    img.setRGB(0, 0, w, h, argb, 0, w);
    ByteArrayOutputStream bos = new ByteArrayOutputStream();
    ImageIO.write(img, "png", bos);
    byte[] png = bos.toByteArray();
    BufferedImage back = ImageIO.read(new ByteArrayInputStream(png));
    int[] got = back.getRGB(0, 0, w, h, null, 0, w);
    if (!java.util.Arrays.equals(got, argb)) {
      throw new IllegalStateException("PNG RGBA no reversible");
    }
    return png;
  }

  // ------------------------------------------------------------ caja negra

  static void blackbox(Path root, Path full) throws Exception {
    for (int set = 1; set <= 6; set++) {
      String dir = "qrcode-" + set;
      Path d = root.resolve(dir);
      // Nombre del archivo sin extensión (en algunos conjuntos, con ceros a la izquierda).
      List<String> numbers = new ArrayList<>();
      try (var files = Files.list(d)) {
        for (Path p : (Iterable<Path>) files::iterator) {
          String n = p.getFileName().toString();
          if (n.endsWith(".png")) {
            numbers.add(n.substring(0, n.length() - 4));
          }
        }
      }
      numbers.sort((x, y) -> Integer.compare(Integer.parseInt(x), Integer.parseInt(y)));
      Set<Integer> subset = new java.util.HashSet<>();
      for (int n : SUBSET.get(dir)) {
        subset.add(n);
      }
      for (String stem : numbers) {
        int n = Integer.parseInt(stem);
        BufferedImage img = ImageIO.read(d.resolve(stem + ".png").toFile());
        int w = img.getWidth();
        int h = img.getHeight();
        int[] argb = img.getRGB(0, 0, w, h, null, 0, w);
        int[] lum = new int[argb.length];
        int[] gray = new int[argb.length];
        for (int i = 0; i < argb.length; i++) {
          lum[i] = luminance(argb[i]);
          gray[i] = 0xFF000000 | (lum[i] * 0x010101);
        }
        String name = String.format(Locale.ROOT, "bb-%d-%02d.png", set, n);
        // El lector solo ve la luminancia: la imagen original y la de grises dan lo mismo.
        for (int r = 0; r < 4; r++) {
          int nw = (r % 2 == 0) ? w : h;
          int nh = (r % 2 == 0) ? h : w;
          String a = decode(nw, nh, rotate(argb, w, h, r));
          String b = decode(nw, nh, rotate(gray, w, h, r));
          if (!a.equals(b)) {
            throw new IllegalStateException(name + ": original y grises no coinciden");
          }
        }
        record(name, w, h, gray);
        byte[] png = grayPng(w, h, lum);
        Path txt = d.resolve(stem + ".txt");
        String txtName = name.replace(".png", ".txt");
        if (full != null) {
          Files.write(full.resolve(name), png);
          if (Files.exists(txt)) {
            Files.copy(txt, full.resolve(txtName), java.nio.file.StandardCopyOption.REPLACE_EXISTING);
          }
        }
        if (subset.contains(n)) {
          Files.write(images.resolve(name), png);
          committedBytes += png.length;
          if (Files.exists(txt)) {
            Files.copy(txt, images.resolve(txtName));
            committedBytes += Files.size(txt);
          }
        }
      }
      System.out.println(dir + ": " + numbers.size() + " imágenes");
    }
  }

  // ------------------------------------------------------------ sintéticas

  /** Guarda una imagen sintética y anota sus cuatro giros. */
  static void save(String desc, int w, int h, int[] argb) throws IOException {
    boolean gray = true;
    for (int p : argb) {
      int a = p >>> 24;
      int r = (p >> 16) & 0xff;
      int g = (p >> 8) & 0xff;
      int b = p & 0xff;
      if (a != 0xFF || r != g || g != b) {
        gray = false;
        break;
      }
    }
    String name = String.format(Locale.ROOT, "syn-%03d-%s.png", syntheticCount++, desc);
    byte[] png;
    if (gray) {
      int[] lum = new int[argb.length];
      for (int i = 0; i < argb.length; i++) {
        lum[i] = argb[i] & 0xff;
      }
      png = grayPng(w, h, lum);
    } else {
      png = argbPng(w, h, argb);
    }
    Files.write(images.resolve(name), png);
    committedBytes += png.length;
    record(name, w, h, argb);
  }

  /** Una matriz de módulos (true = oscuro). */
  record Symbol(String label, boolean[][] m) {
    int side() {
      return m.length;
    }
  }

  static List<Symbol> readMatrices(Path file) throws IOException {
    List<Symbol> out = new ArrayList<>();
    List<String> lines = Files.readAllLines(file);
    for (int i = 0; i < lines.size(); i++) {
      String line = lines.get(i);
      if (!line.startsWith("qr ")) {
        continue;
      }
      String[] f = line.split(" ");
      int side = Integer.parseInt(f[5]);
      boolean[][] m = new boolean[side][side];
      for (int y = 0; y < side; y++) {
        String row = lines.get(i + 1 + y);
        for (int x = 0; x < side; x++) {
          m[y][x] = row.charAt(x) == '1';
        }
      }
      out.add(new Symbol("v" + f[2] + f[1], m));
      i += side;
    }
    return out;
  }

  /** Homografía (3x3, por filas) que lleva el cuadrado (0,0)-(s,s) al cuadrilátero dado. */
  static double[] squareToQuad(double s, double[] q) {
    double x0 = q[0], y0 = q[1], x1 = q[2], y1 = q[3], x2 = q[4], y2 = q[5], x3 = q[6], y3 = q[7];
    double dx3 = x0 - x1 + x2 - x3;
    double dy3 = y0 - y1 + y2 - y3;
    double a, b, c, d, e, f, g, hh;
    if (dx3 == 0 && dy3 == 0) {
      a = x1 - x0; b = x2 - x1; c = x0;
      d = y1 - y0; e = y2 - y1; f = y0;
      g = 0; hh = 0;
    } else {
      double dx1 = x1 - x2, dx2 = x3 - x2, dy1 = y1 - y2, dy2 = y3 - y2;
      double den = dx1 * dy2 - dx2 * dy1;
      g = (dx3 * dy2 - dx2 * dy3) / den;
      hh = (dx1 * dy3 - dx3 * dy1) / den;
      a = x1 - x0 + g * x1; b = x3 - x0 + hh * x3; c = x0;
      d = y1 - y0 + g * y1; e = y3 - y0 + hh * y3; f = y0;
      // Con (u,v) en [0,1]: x = (a u + b v + c) / (g u + h v + 1).
      return scaleIn(new double[] {a, b, c, d, e, f, g, hh, 1}, s);
    }
    // Afín: (0,0)->q0, (1,0)->q1, (1,1)->q2, así que b va de q1 a q2.
    return scaleIn(new double[] {a, b, c, d, e, f, g, hh, 1}, s);
  }

  /** Cambia la entrada de [0,1] a [0,s]. */
  static double[] scaleIn(double[] m, double s) {
    return new double[] {m[0] / s, m[1] / s, m[2], m[3] / s, m[4] / s, m[5], m[6] / s, m[7] / s, m[8]};
  }

  static double[] invert(double[] m) {
    double a = m[0], b = m[1], c = m[2], d = m[3], e = m[4], f = m[5], g = m[6], h = m[7], i = m[8];
    double A = e * i - f * h, B = -(d * i - f * g), C = d * h - e * g;
    double D = -(b * i - c * h), E = a * i - c * g, F = -(a * h - b * g);
    double G = b * f - c * e, H = -(a * f - c * d), I = a * e - b * d;
    double det = a * A + b * B + c * C;
    return new double[] {A / det, D / det, G / det, B / det, E / det, H / det, C / det, F / det, I / det};
  }

  /** Un símbolo colocado: su matriz y la homografía inversa (imagen -> módulos). */
  record Placed(boolean[][] m, double[] inv) {}

  /**
   * Cobertura oscura de cada píxel (0..1), con `ss` x `ss` muestras por
   * píxel: oscuro si cae en un módulo oscuro de algún símbolo.
   */
  static double[] coverage(int w, int h, List<Placed> placed, int ss) {
    double[] cov = new double[w * h];
    for (int y = 0; y < h; y++) {
      for (int x = 0; x < w; x++) {
        int dark = 0;
        for (int sy = 0; sy < ss; sy++) {
          for (int sx = 0; sx < ss; sx++) {
            double px = x + (sx + 0.5) / ss;
            double py = y + (sy + 0.5) / ss;
            for (Placed p : placed) {
              double[] m = p.inv;
              double z = m[6] * px + m[7] * py + m[8];
              double u = (m[0] * px + m[1] * py + m[2]) / z;
              double v = (m[3] * px + m[4] * py + m[5]) / z;
              int side = p.m.length;
              if (u >= 0 && v >= 0 && u < side && v < side && p.m[(int) v][(int) u]) {
                dark++;
                break;
              }
            }
          }
        }
        cov[y * w + x] = dark / (double) (ss * ss);
      }
    }
    return cov;
  }

  static double[] blur(double[] img, int w, int h, double sigma) {
    int r = (int) Math.ceil(3 * sigma);
    double[] k = new double[2 * r + 1];
    double sum = 0;
    for (int i = -r; i <= r; i++) {
      k[i + r] = Math.exp(-(i * i) / (2 * sigma * sigma));
      sum += k[i + r];
    }
    for (int i = 0; i < k.length; i++) {
      k[i] /= sum;
    }
    double[] tmp = new double[img.length];
    double[] outp = new double[img.length];
    for (int y = 0; y < h; y++) {
      for (int x = 0; x < w; x++) {
        double acc = 0;
        for (int i = -r; i <= r; i++) {
          int xx = Math.min(w - 1, Math.max(0, x + i));
          acc += k[i + r] * img[y * w + xx];
        }
        tmp[y * w + x] = acc;
      }
    }
    for (int y = 0; y < h; y++) {
      for (int x = 0; x < w; x++) {
        double acc = 0;
        for (int i = -r; i <= r; i++) {
          int yy = Math.min(h - 1, Math.max(0, y + i));
          acc += k[i + r] * tmp[yy * w + x];
        }
        outp[y * w + x] = acc;
      }
    }
    return outp;
  }

  static int clamp(long v) {
    return (int) Math.max(0, Math.min(255, v));
  }

  /** Colorea la cobertura: mezcla canal a canal (también el alfa) entre claro y oscuro. */
  static int[] paint(double[] cov, int light, int dark) {
    int[] px = new int[cov.length];
    for (int i = 0; i < cov.length; i++) {
      double c = cov[i];
      int p = 0;
      for (int shift = 24; shift >= 0; shift -= 8) {
        int l = (light >>> shift) & 0xff;
        int d = (dark >>> shift) & 0xff;
        p |= clamp(Math.round(l + (d - l) * c)) << shift;
      }
      px[i] = p;
    }
    return px;
  }

  static int gray(int v) {
    return 0xFF000000 | (v * 0x010101);
  }

  /** Ruido gaussiano en los canales de color (el mismo en los tres si `mono`). */
  static void noise(int[] px, double sigma, long seed, boolean mono) {
    Random rnd = new Random(seed);
    for (int i = 0; i < px.length; i++) {
      int p = px[i];
      double n = rnd.nextGaussian() * sigma;
      int q = p & 0xFF000000;
      for (int shift = 16; shift >= 0; shift -= 8) {
        double nn = mono ? n : rnd.nextGaussian() * sigma;
        q |= clamp(Math.round(((p >>> shift) & 0xff) + nn)) << shift;
      }
      px[i] = q;
    }
  }

  static int[] jpeg(int[] argb, int w, int h, float quality) throws IOException {
    BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_INT_RGB);
    img.setRGB(0, 0, w, h, argb, 0, w);
    ImageWriter writer = ImageIO.getImageWritersByFormatName("jpeg").next();
    ImageWriteParam param = writer.getDefaultWriteParam();
    param.setCompressionMode(ImageWriteParam.MODE_EXPLICIT);
    param.setCompressionQuality(quality);
    ByteArrayOutputStream bos = new ByteArrayOutputStream();
    try (MemoryCacheImageOutputStream ios = new MemoryCacheImageOutputStream(bos)) {
      writer.setOutput(ios);
      writer.write(null, new IIOImage(img, null, null), param);
    }
    writer.dispose();
    BufferedImage back = ImageIO.read(new ByteArrayInputStream(bos.toByteArray()));
    return back.getRGB(0, 0, w, h, null, 0, w);
  }

  /**
   * Cómo dibujar un símbolo: tamaño de módulo en píxeles, margen en módulos,
   * giro en grados, inclinaciones de perspectiva, desplazamiento subpíxel,
   * desenfoque, ruido, colores y retoques.
   */
  static final class Style {
    String name;
    double module = 3;
    double margin = 4;
    double angle;
    double tiltX;
    double tiltY;
    double offset;
    double blur;
    double noise;
    int light = gray(255);
    int dark = gray(0);
    boolean mirror;
    double cropRight;
    boolean hideFinder;
    double damage;
    float jpeg;
    boolean shadow;
    int canvasW;
    int canvasH;

    Style(String name) {
      this.name = name;
    }

    Style module(double m) { module = m; return this; }
    Style margin(double m) { margin = m; return this; }
    Style angle(double a) { angle = a; return this; }
    Style tilt(double x, double y) { tiltX = x; tiltY = y; return this; }
    Style offset(double o) { offset = o; return this; }
    Style blur(double s) { blur = s; return this; }
    Style noise(double s) { noise = s; return this; }
    Style colors(int l, int d) { light = l; dark = d; return this; }
    Style mirror() { mirror = true; return this; }
    Style cropRight(double f) { cropRight = f; return this; }
    Style hideFinder() { hideFinder = true; return this; }
    Style damage(double f) { damage = f; return this; }
    Style jpeg(float q) { jpeg = q; return this; }
    Style shadow() { shadow = true; return this; }
    Style canvas(int w, int h) { canvasW = w; canvasH = h; return this; }
  }

  /** Las esquinas del símbolo (sin margen) en la imagen, centradas en (cx, cy). */
  static double[] corners(int side, Style s, double cx, double cy) {
    double half = side * s.module / 2;
    double[][] base = {{-half, -half}, {half, -half}, {half, half}, {-half, half}};
    double[] q = new double[8];
    double rad = Math.toRadians(s.angle);
    for (int i = 0; i < 4; i++) {
      double x = base[i][0];
      double y = base[i][1];
      double xx = x * (1 + s.tiltX * y / half);
      double yy = y * (1 + s.tiltY * x / half);
      q[2 * i] = cx + xx * Math.cos(rad) - yy * Math.sin(rad);
      q[2 * i + 1] = cy + xx * Math.sin(rad) + yy * Math.cos(rad);
    }
    return q;
  }

  static void render(Symbol sym, Style s, long seed) throws IOException {
    boolean[][] m = sym.m;
    int side = m.length;
    if (s.hideFinder || s.damage > 0) {
      m = new boolean[side][];
      for (int y = 0; y < side; y++) {
        m[y] = sym.m[y].clone();
      }
      if (s.hideFinder) {
        // Se borra el patrón de búsqueda de arriba a la derecha.
        for (int y = 0; y < 8; y++) {
          for (int x = side - 8; x < side; x++) {
            m[y][x] = false;
          }
        }
      }
      if (s.damage > 0) {
        // Manchas de 3x3 módulos, claras u oscuras, fuera de los patrones de búsqueda.
        Random rnd = new Random(seed);
        int spots = (int) Math.round(s.damage * side * side / 9.0);
        for (int k = 0; k < spots; k++) {
          int x0 = 9 + rnd.nextInt(Math.max(1, side - 12));
          int y0 = 9 + rnd.nextInt(Math.max(1, side - 12));
          boolean v = rnd.nextBoolean();
          for (int y = y0; y < Math.min(side, y0 + 3); y++) {
            for (int x = x0; x < Math.min(side, x0 + 3); x++) {
              m[y][x] = v;
            }
          }
        }
      }
    }
    // Tamaño: el del símbolo girado y con margen, o el lienzo dado.
    double[] q0 = corners(side, s, 0, 0);
    double minX = Double.MAX_VALUE, maxX = -Double.MAX_VALUE, minY = Double.MAX_VALUE, maxY = -Double.MAX_VALUE;
    for (int i = 0; i < 4; i++) {
      minX = Math.min(minX, q0[2 * i]);
      maxX = Math.max(maxX, q0[2 * i]);
      minY = Math.min(minY, q0[2 * i + 1]);
      maxY = Math.max(maxY, q0[2 * i + 1]);
    }
    double pad = s.margin * s.module;
    int w = s.canvasW > 0 ? s.canvasW : (int) Math.ceil(maxX - minX + 2 * pad);
    int h = s.canvasH > 0 ? s.canvasH : (int) Math.ceil(maxY - minY + 2 * pad);
    double cx = s.canvasW > 0 ? w * 0.45 : pad - minX + s.offset;
    double cy = s.canvasH > 0 ? h * 0.55 : pad - minY + s.offset;
    double[] q = corners(side, s, cx, cy);
    double[] inv = invert(squareToQuad(side, q));
    double[] cov = coverage(w, h, List.of(new Placed(m, inv)), 4);
    if (s.cropRight > 0) {
      int keep = (int) Math.round(w - (side * s.module) * s.cropRight - pad);
      w = Math.max(1, keep);
      double[] c2 = new double[w * h];
      int oldW = (int) Math.round(cov.length / (double) h);
      for (int y = 0; y < h; y++) {
        System.arraycopy(cov, y * oldW, c2, y * w, w);
      }
      cov = c2;
    }
    if (s.blur > 0) {
      cov = blur(cov, w, h, s.blur);
    }
    if (s.mirror) {
      double[] c2 = new double[cov.length];
      for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
          c2[y * w + x] = cov[y * w + (w - 1 - x)];
        }
      }
      cov = c2;
    }
    int[] px = paint(cov, s.light, s.dark);
    if (s.shadow) {
      // Iluminación desigual: oscurece hacia la esquina inferior derecha.
      for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
          double f = 1 - 0.6 * (x + y) / (double) (w + h);
          int p = px[y * w + x];
          int r = clamp(Math.round(((p >> 16) & 0xff) * f));
          int g = clamp(Math.round(((p >> 8) & 0xff) * f));
          int b = clamp(Math.round((p & 0xff) * f));
          px[y * w + x] = (p & 0xFF000000) | (r << 16) | (g << 8) | b;
        }
      }
    }
    if (s.noise > 0) {
      boolean mono = isGray(s.light) && isGray(s.dark);
      noise(px, s.noise, seed * 31 + 7, mono);
    }
    if (s.jpeg > 0) {
      px = jpeg(px, w, h, s.jpeg);
    }
    save(sym.label + "-" + s.name, w, h, px);
  }

  static boolean isGray(int p) {
    int r = (p >> 16) & 0xff;
    int g = (p >> 8) & 0xff;
    int b = p & 0xff;
    return r == g && g == b && (p >>> 24) == 0xFF;
  }

  static List<Style> styles(int side) {
    List<Style> l = new ArrayList<>();
    l.add(new Style("m1").module(1).margin(4));
    l.add(new Style("m2-q0").module(2).margin(0));
    l.add(new Style("m3-q2").module(3).margin(2));
    l.add(new Style("m4-q1").module(4).margin(1));
    if (side <= 33) {
      l.add(new Style("m8-q4").module(8).margin(4));
    }
    l.add(new Style("frac").module(2.6).margin(3).offset(0.3));
    l.add(new Style("rot5").module(3).angle(5));
    l.add(new Style("rot30").module(3).angle(30));
    l.add(new Style("rot45").module(2.5).angle(45));
    l.add(new Style("persp1").module(3).tilt(0.15, 0));
    l.add(new Style("persp2").module(3).tilt(0.25, -0.1).angle(12));
    l.add(new Style("blur1").module(3).blur(1.0));
    l.add(new Style("blur2").module(4).blur(2.5));
    l.add(new Style("noise20").module(3).noise(20));
    l.add(new Style("noise60").module(3).noise(60));
    l.add(new Style("lowc").module(3).colors(gray(140), gray(110)));
    l.add(new Style("lowc2").module(3).colors(gray(131), gray(125)).noise(2));
    l.add(new Style("invert").module(3).colors(gray(0), gray(255)));
    l.add(new Style("mirror").module(3).mirror());
    l.add(new Style("crop").module(3).cropRight(0.25));
    l.add(new Style("nofinder").module(3).hideFinder());
    l.add(new Style("damage").module(3).damage(0.12));
    l.add(new Style("damage-light").module(3).damage(0.02));
    l.add(new Style("blue-yellow").module(3).colors(0xFFFFEB3B, 0xFF1A237E));
    l.add(new Style("red-white").module(3).colors(0xFFFFFFFF, 0xFFE53935));
    l.add(new Style("alpha").module(3).colors(0x00FFFFFF, 0x80000000));
    l.add(new Style("jpeg").module(3).colors(0xFFF5F0E6, 0xFF202830).jpeg(0.3f));
    l.add(new Style("shadow").module(3).shadow().noise(4));
    l.add(new Style("canvas").module(2).canvas(640, 480));
    return l;
  }

  static void synthetic(Path matricesFile) throws Exception {
    List<Symbol> all = readMatrices(matricesFile);
    // Una de cada versión, y una de cada 9 del resto.
    List<Symbol> chosen = new ArrayList<>();
    Set<Integer> versions = new java.util.HashSet<>();
    for (int i = 0; i < all.size(); i++) {
      Symbol s = all.get(i);
      if (versions.add(s.side()) || i % 9 == 0) {
        chosen.add(new Symbol(String.format(Locale.ROOT, "%03d%s", i, s.label), s.m));
      }
    }
    // Todos los estilos con dos símbolos (el de la tarjeta de contacto y uno pequeño);
    // con el resto, tres estilos rotando.
    int k = 0;
    boolean smallAnchor = false;
    for (Symbol s : chosen) {
      List<Style> st = styles(s.side());
      boolean anchor = k == 0;
      if (!smallAnchor && s.side() == 21) {
        anchor = smallAnchor = true;
      }
      if (anchor) {
        for (Style style : st) {
          render(s, style, k * 1000L + style.name.hashCode());
        }
      } else {
        for (int j = 0; j < 3; j++) {
          Style style = st.get((k * 3 + j) % st.size());
          // Las versiones grandes, con módulos pequeños (para no pasar de
          // ~5 MB en el repositorio).
          if (s.side() > 57 && style.module > 2) {
            style.module(2);
          }
          render(s, style, k * 1000L + j);
        }
      }
      k++;
    }
    twoSymbols(chosen.get(0), chosen.get(5));
    customSymbols();
    encoderHints();
    noCode();
  }

  /** Dos símbolos en la misma imagen: cuál se lee depende del orden de búsqueda. */
  static void twoSymbols(Symbol a, Symbol b) throws IOException {
    for (int variant = 0; variant < 3; variant++) {
      int w = 420;
      int h = 260;
      Style sa = new Style("a").module(variant == 2 ? 2 : 3);
      Style sb = new Style("b").module(3).angle(variant == 1 ? 20 : 0);
      double[] qa = corners(a.side(), sa, 110, 130);
      double[] qb = corners(b.side(), sb, 310, variant == 0 ? 130 : 120);
      List<Placed> p = List.of(
          new Placed(a.m, invert(squareToQuad(a.side(), qa))),
          new Placed(b.m, invert(squareToQuad(b.side(), qb))));
      int[] px = paint(coverage(w, h, p, 3), gray(250), gray(10));
      save("two-" + variant, w, h, px);
    }
  }

  // ------------------------------------------------------------ flujos a mano

  static final Method TERMINATE;
  static final Method INTERLEAVE;
  static final Method CHOOSE_MASK;
  static final Method BUILD_MATRIX;

  static {
    try {
      TERMINATE = Encoder.class.getDeclaredMethod("terminateBits", int.class, BitArray.class);
      INTERLEAVE = Encoder.class.getDeclaredMethod("interleaveWithECBytes",
          BitArray.class, int.class, int.class, int.class);
      CHOOSE_MASK = Encoder.class.getDeclaredMethod("chooseMaskPattern",
          BitArray.class, ErrorCorrectionLevel.class, Version.class, ByteMatrix.class);
      Class<?> mu = Class.forName("com.google.zxing.qrcode.encoder.MatrixUtil");
      BUILD_MATRIX = mu.getDeclaredMethod("buildMatrix",
          BitArray.class, ErrorCorrectionLevel.class, Version.class, int.class, ByteMatrix.class);
      for (Method m : new Method[] {TERMINATE, INTERLEAVE, CHOOSE_MASK, BUILD_MATRIX}) {
        m.setAccessible(true);
      }
    } catch (ReflectiveOperationException e) {
      throw new ExceptionInInitializerError(e);
    }
  }

  /** Un flujo de bits a mano. */
  static final class Bits {
    final BitArray a = new BitArray();

    Bits put(int value, int n) {
      a.appendBits(value, n);
      return this;
    }

    Bits bytes(byte[] b) {
      for (byte x : b) {
        a.appendBits(x & 0xFF, 8);
      }
      return this;
    }

    /** Segmento de bytes (versiones 1-9: recuento de 8 bits). */
    Bits byteSeg(byte[] b) {
      return put(0x4, 4).put(b.length, 8).bytes(b);
    }

    /** ECI de 1, 2 o 3 bytes. */
    Bits eci(int v) {
      put(0x7, 4);
      if (v < 128) {
        return put(v, 8);
      } else if (v < 16384) {
        return put(0x8000 | v, 16);
      }
      return put(0xC00000 | v, 24);
    }
  }

  static byte[] b(int... v) {
    byte[] o = new byte[v.length];
    for (int i = 0; i < v.length; i++) {
      o[i] = (byte) v[i];
    }
    return o;
  }

  static byte[] enc(String s, String cs) {
    return s.getBytes(Charset.forName(cs));
  }

  /** Símbolo de versión `version` y nivel M con esos bits; `terminate` añade fin y relleno de ZXing. */
  static Symbol custom(String label, Bits bits, int version, boolean terminate) throws Exception {
    Version v = Version.getVersionForNumber(version);
    ErrorCorrectionLevel ec = ErrorCorrectionLevel.M;
    int total = v.getTotalCodewords();
    Version.ECBlocks blocks = v.getECBlocksForLevel(ec);
    int data = total - blocks.getTotalECCodewords();
    BitArray a = bits.a;
    if (a.getSize() > data * 8) {
      throw new IllegalStateException(label + ": no cabe");
    }
    if (terminate) {
      TERMINATE.invoke(null, data, a);
    } else {
      while (a.getSize() % 8 != 0) {
        a.appendBit(false);
      }
      for (int i = 0; a.getSizeInBytes() < data; i++) {
        a.appendBits((i & 1) == 0 ? 0xEC : 0x11, 8);
      }
    }
    BitArray fin = (BitArray) INTERLEAVE.invoke(null, a, total, data, blocks.getNumBlocks());
    int dim = v.getDimensionForVersion();
    ByteMatrix matrix = new ByteMatrix(dim, dim);
    int mask = (Integer) CHOOSE_MASK.invoke(null, fin, ec, v, matrix);
    BUILD_MATRIX.invoke(null, fin, ec, v, mask, matrix);
    boolean[][] m = new boolean[dim][dim];
    for (int y = 0; y < dim; y++) {
      for (int x = 0; x < dim; x++) {
        m[y][x] = matrix.get(x, y) == 1;
      }
    }
    return new Symbol("bits-" + label, m);
  }

  static byte[] range(int from, int to) {
    byte[] o = new byte[to - from];
    for (int i = from; i < to; i++) {
      o[i - from] = (byte) i;
    }
    return o;
  }

  static void customSymbols() throws Exception {
    List<Symbol> l = new ArrayList<>();
    l.add(custom("eci26-utf8", new Bits().eci(26).byteSeg(enc("héllo € 😀", "UTF-8")), 3, true));
    l.add(custom("eci20-sjis", new Bits().eci(20).byteSeg(enc("日本語テキスト", "SJIS")), 3, true));
    l.add(custom("kanji", new Bits().put(0x8, 4).put(2, 8).put(0xD9F, 13).put(0x1AAA, 13), 2, true));
    // Hanzi, subconjunto 1 (GB2312): 中 (D6D0) y 文 (CEC4).
    l.add(custom("hanzi", new Bits().put(0xD, 4).put(1, 4).put(2, 8)
        .put(hanzi(0xD6D0), 13).put(hanzi(0xCEC4), 13), 2, true));
    // Hanzi de otro subconjunto: se lee el recuento y nada más.
    l.add(custom("hanzi-subset2", new Bits().put(0xD, 4).put(2, 4).put(1, 8)
        .byteSeg(enc("tras", "US-ASCII")), 2, true));
    l.add(custom("fnc1-first", new Bits().put(0x5, 4).put(0x2, 4).put(11, 9)
        .put(alnum("01"), 11).put(alnum("%%"), 11).put(alnum("A%"), 11).put(alnum("BC"), 11)
        .put(alnum("%D"), 11).put(alnum("E"), 6), 2, true));
    // FNC1 en segunda posición: ZXing no lee el indicador de aplicación.
    l.add(custom("fnc1-second", new Bits().put(0x9, 4).put(0x2, 4).put(4, 9)
        .put(alnum("A%"), 11).put(alnum("%B"), 11), 2, true));
    l.add(custom("append", new Bits().put(0x3, 4).put(0x12, 8).put(0x34, 8)
        .byteSeg(enc("parte 1 de 3", "US-ASCII")), 2, true));
    l.add(custom("mixed", new Bits().put(0x1, 4).put(5, 10).put(123, 10).put(45, 7)
        .put(0x2, 4).put(3, 9).put(alnum("AB"), 11).put(alnum("C"), 6)
        .byteSeg(enc("ñ", "ISO-8859-1")).put(0x8, 4).put(1, 8).put(0xD9F, 13), 3, true));
    l.add(custom("empty", new Bits(), 1, true));
    l.add(custom("no-terminator", new Bits().byteSeg(enc("sin fin", "US-ASCII")), 1, false));
    l.add(custom("bad-mode", new Bits().put(0x6, 4).put(0, 8), 1, true));
    l.add(custom("numeric-1000", new Bits().put(0x1, 4).put(3, 10).put(1000, 10), 1, true));
    l.add(custom("numeric-99", new Bits().put(0x1, 4).put(2, 10).put(100, 7), 1, true));
    l.add(custom("alnum-45", new Bits().put(0x2, 4).put(1, 9).put(45, 6), 1, true));
    l.add(custom("bytes-short", new Bits().put(0x4, 4).put(200, 8).bytes(enc("corto", "US-ASCII")), 1, true));
    l.add(custom("append-short", new Bits().put(0x3, 4), 1, false));
    l.add(custom("utf16-bom", new Bits().byteSeg(b(0xFE, 0xFF, 0x00, 0x41, 0xD8, 0x3D, 0xDE, 0x00, 0xDC, 0x00)), 2, true));
    l.add(custom("utf16-bom-le", new Bits().byteSeg(b(0xFF, 0xFE, 0x41, 0x00, 0x3D, 0xD8)), 2, true));
    l.add(custom("eci25-utf16be", new Bits().eci(25).byteSeg(b(0xFE, 0xFF, 0x00, 0x41, 0xD8, 0x00, 0x00)), 2, true));
    l.add(custom("eci26-bad-utf8", new Bits().eci(26).byteSeg(b(0x41, 0xED, 0xA0, 0x80, 0xF0, 0x9F, 0x98, 0xC3, 0x28, 0xE2, 0x82)), 2, true));
    l.add(custom("guess-bad-utf8", new Bits().byteSeg(b(0x80, 0xFF, 0x41, 0xC3)), 1, true));
    l.add(custom("guess-sjis-short", new Bits().byteSeg(b(0x41, 0xA9)), 1, true));
    l.add(custom("guess-latin1", new Bits().byteSeg(enc("José Martí, señal", "ISO-8859-1")), 2, true));
    l.add(custom("eci-change", new Bits().eci(26).byteSeg(enc("ñ", "UTF-8")).eci(3)
        .byteSeg(enc("ñ", "ISO-8859-1")).eci(7).byteSeg(enc("Жж", "ISO-8859-5")), 3, true));
    l.add(custom("eci170-ascii", new Bits().eci(170).byteSeg(b(0x41, 0xC1, 0x7F)), 1, true));
    l.add(custom("eci899", new Bits().eci(899).byteSeg(b(0x41)), 1, true));
    l.add(custom("eci900", new Bits().eci(900).byteSeg(b(0x41)), 1, true));
    l.add(custom("eci12", new Bits().eci(12).byteSeg(b(0x41, 0xC0)), 1, true));
    l.add(custom("eci16", new Bits().eci(16).byteSeg(b(0x41, 0xC0)), 1, true));
    l.add(custom("eci-bad-prefix", new Bits().put(0x7, 4).put(0xE0, 8).put(0, 16), 1, true));
    l.add(custom("eci29-gb18030", new Bits().eci(29).byteSeg(b(0xB0, 0xA1, 0x81, 0x30, 0x81, 0x30,
        0x90, 0x30, 0x81, 0x30, 0x84, 0x31, 0xA5, 0x30, 0x81, 0x7F, 0x81)), 2, true));
    l.add(custom("eci28-big5", new Bits().eci(28).byteSeg(b(0xA4, 0x40, 0xA4, 0xA4, 0x81, 0x40, 0xA4)), 2, true));
    l.add(custom("eci30-euckr", new Bits().eci(30).byteSeg(b(0xB0, 0xA1, 0xC7, 0xD1, 0xA1, 0x41, 0xB0)), 2, true));
    l.add(custom("eci20-sjis-bad", new Bits().eci(20).byteSeg(b(0x81, 0x20, 0x81, 0xFD, 0xA0, 0x93, 0x5F, 0x85, 0x40)), 2, true));
    // Todos los juegos de un byte, con sus 128 bytes altos.
    int[] eciSingle = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 18, 21, 22, 23, 24, 27};
    for (int v : eciSingle) {
      l.add(custom("eci" + v + "-high", new Bits().eci(v).byteSeg(range(0x80, 0x100)), 9, true));
    }
    for (Symbol s : l) {
      render(s, new Style("m3").module(3).margin(4), 1);
    }
    // Algunos, además, girados y en color.
    render(l.get(0), new Style("rot20").module(3).angle(20), 2);
    render(l.get(3), new Style("persp").module(4).tilt(0.2, 0.1), 3);
    render(l.get(7), new Style("blue-yellow").module(3).colors(0xFFFFEB3B, 0xFF1A237E), 4);
  }

  static int hanzi(int gb) {
    int v = gb >= 0xB0A1 ? gb - 0xA6A1 : gb - 0xA1A1;
    return (v >> 8) * 0x60 + (v & 0xFF);
  }

  static int alnum(String two) {
    String chars = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
    if (two.length() == 1) {
      return chars.indexOf(two.charAt(0));
    }
    return chars.indexOf(two.charAt(0)) * 45 + chars.indexOf(two.charAt(1));
  }

  /** Encoder.encode de ZXing con pistas: ECI, kanji, GS1 y el codificador mínimo. */
  static void encoderHints() throws Exception {
    Object[][] cases = {
      {"utf8", "Ñandú 😀 señal", Map.of(EncodeHintType.CHARACTER_SET, "UTF-8")},
      {"sjis-kanji", "日本語漢字", Map.of(EncodeHintType.CHARACTER_SET, "Shift_JIS")},
      {"gs1", "01049123451234591597033130128%10ABC123",
          Map.of(EncodeHintType.GS1_FORMAT, Boolean.TRUE)},
      {"compact", "ABC123 ñandú 日本 Ω 1234567890",
          Map.of(EncodeHintType.QR_COMPACT, Boolean.TRUE)},
      {"cp1251", "Привет", Map.of(EncodeHintType.CHARACTER_SET, "windows-1251")},
      {"utf16be", "UTF-16 Ω", Map.of(EncodeHintType.CHARACTER_SET, "UTF-16BE")},
    };
    for (Object[] c : cases) {
      @SuppressWarnings("unchecked")
      Map<EncodeHintType, Object> h = (Map<EncodeHintType, Object>) c[2];
      ByteMatrix bm = Encoder.encode((String) c[1], ErrorCorrectionLevel.L, h).getMatrix();
      boolean[][] m = new boolean[bm.getHeight()][bm.getWidth()];
      for (int y = 0; y < bm.getHeight(); y++) {
        for (int x = 0; x < bm.getWidth(); x++) {
          m[y][x] = bm.get(x, y) == 1;
        }
      }
      render(new Symbol("zx-" + c[0], m), new Style("m3").module(3).margin(4), 5);
    }
  }

  /** Imágenes sin código: blancas, ruido, damero, diminutas, alargadas. */
  static void noCode() throws IOException {
    int[] white = new int[100 * 100];
    java.util.Arrays.fill(white, gray(255));
    save("blank", 100, 100, white);
    int[] one = {gray(0)};
    save("one-pixel", 1, 1, one);
    Random rnd = new Random(42);
    int[] noise = new int[200 * 150];
    for (int i = 0; i < noise.length; i++) {
      noise[i] = gray(rnd.nextInt(256));
    }
    save("noise", 200, 150, noise);
    int[] checker = new int[120 * 120];
    for (int y = 0; y < 120; y++) {
      for (int x = 0; x < 120; x++) {
        checker[y * 120 + x] = ((x / 6 + y / 6) & 1) == 0 ? gray(0) : gray(255);
      }
    }
    save("checker", 120, 120, checker);
    int[] wide = new int[1000 * 20];
    for (int y = 0; y < 20; y++) {
      for (int x = 0; x < 1000; x++) {
        wide[y * 1000 + x] = (x / 7) % 2 == 0 ? gray(20) : gray(230);
      }
    }
    save("wide", 1000, 20, wide);
    // Patrones de búsqueda sueltos, sin datos.
    boolean[][] finders = new boolean[25][25];
    for (int[] o : new int[][] {{0, 0}, {18, 0}, {0, 18}}) {
      for (int y = 0; y < 7; y++) {
        for (int x = 0; x < 7; x++) {
          boolean ring = x == 0 || y == 0 || x == 6 || y == 6;
          boolean core = x >= 2 && x <= 4 && y >= 2 && y <= 4;
          finders[o[1] + y][o[0] + x] = ring || core;
        }
      }
    }
    render(new Symbol("finders-only", finders), new Style("m4").module(4), 6);
  }

  static {
    // Sin pantalla: solo se usan BufferedImage e ImageIO.
    System.setProperty("java.awt.headless", "true");
  }
}
