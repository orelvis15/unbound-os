// SPDX-License-Identifier: Apache-2.0
//
// Tablas de juegos de caracteres y valores de referencia para rust/qr.
//
// El decodificador QR de ZXing convierte los bytes de cada segmento con
// `new String(bytes, charset)` de la JVM. Este programa saca de la JVM lo
// necesario para hacer lo mismo en Rust sin dependencias:
//
//   java tools/CharsetTables.java tables src/charset
//     Escribe las tablas de los juegos de un byte (`<nombre>.sb`: 256 u16 LE,
//     el carácter de cada byte, U+FFFD si no tiene) y de dos bytes
//     (`<nombre>.db`, formato en src/charset.rs). Antes de escribir, comprueba
//     que el modelo de decodificación de src/charset.rs (el de
//     `sun.nio.cs.DoubleByte.Decoder`) da exactamente lo mismo que la JVM con
//     todos los bytes, todos los pares y 60 000 secuencias al azar. GB18030 va
//     aparte (`GB18030.gb`), con su propio modelo, comprobado igual y además
//     con todas las secuencias de cuatro bytes.
//
//   java tools/CharsetTables.java golden tests/golden/charsets.txt [--exhaustive]
//     Escribe, por juego de caracteres y familia de entradas, un hash FNV-1a
//     de 64 bits de lo que devuelve `new String(bytes, charset)` (unidades
//     UTF-16). La prueba `charset::tests::golden` de src/charset.rs genera
//     las mismas familias y exige los mismos hashes. Con --exhaustive añade
//     todas las secuencias de 3 bytes (16,7 millones por juego; solo para
//     comprobar a mano con `cargo test --release`).
//
// Los nombres son los de `CharacterSetECI` de ZXing (que es como ZXing los
// pide a la JVM) más `UTF-16` (el de `StringUtils.guessCharset` con BOM) y
// `GB2312` (el del modo hanzi).

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintWriter;
import java.nio.charset.Charset;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

public final class CharsetTables {

  /** Juegos de un byte de CharacterSetECI que la JVM admite. */
  static final String[] SINGLE_BYTE = {
    "Cp437", "ISO8859_2", "ISO8859_3", "ISO8859_4", "ISO8859_5", "ISO8859_6", "ISO8859_7",
    "ISO8859_8", "ISO8859_9", "ISO8859_11", "ISO8859_13", "ISO8859_15", "ISO8859_16",
    "Cp1250", "Cp1251", "Cp1252", "Cp1256",
  };

  /** Juegos de dos bytes (`sun.nio.cs.DoubleByte`). */
  static final String[] DOUBLE_BYTE = {"SJIS", "GB2312", "EUC_KR", "Big5"};

  /** Todos los que se comprueban en el archivo de referencia. */
  static final String[] GOLDEN = {
    "ISO8859_1", "ASCII", "UTF8", "UTF-16", "UnicodeBigUnmarked",
    "Cp437", "ISO8859_2", "ISO8859_3", "ISO8859_4", "ISO8859_5", "ISO8859_6", "ISO8859_7",
    "ISO8859_8", "ISO8859_9", "ISO8859_11", "ISO8859_13", "ISO8859_15", "ISO8859_16",
    "Cp1250", "Cp1251", "Cp1252", "Cp1256",
    "SJIS", "GB2312", "EUC_KR", "Big5", "GB18030",
  };

  public static void main(String[] args) throws IOException {
    if (args.length >= 2 && args[0].equals("tables")) {
      writeTables(Paths.get(args[1]));
    } else if (args.length >= 2 && args[0].equals("golden")) {
      boolean exhaustive = args.length > 2 && args[2].equals("--exhaustive");
      writeGolden(Paths.get(args[1]), exhaustive);
    } else {
      System.err.println("uso: tables <dir> | golden <archivo> [--exhaustive]");
      System.exit(2);
    }
  }

  static String decode(Charset cs, byte[] bytes) {
    return new String(bytes, cs);
  }

  // ---------------------------------------------------------------- tablas

  static void writeTables(Path dir) throws IOException {
    Files.createDirectories(dir);
    for (String name : SINGLE_BYTE) {
      Charset cs = Charset.forName(name);
      ByteArrayOutputStream out = new ByteArrayOutputStream();
      for (int b = 0; b < 256; b++) {
        String s = decode(cs, new byte[] {(byte) b});
        if (s.length() != 1) {
          throw new IllegalStateException(name + ": byte " + b + " da " + s.length() + " chars");
        }
        putChar(out, s.charAt(0));
      }
      Files.write(dir.resolve(name + ".sb"), out.toByteArray());
      System.out.println(name + ".sb (" + cs.name() + ")");
    }
    for (String name : DOUBLE_BYTE) {
      DoubleByteModel model = DoubleByteModel.extract(Charset.forName(name));
      model.verify();
      Files.write(dir.resolve(name + ".db"), model.serialize());
      System.out.println(name + ".db (" + model.cs.name() + "): " + model.leadCount()
          + " bytes iniciales, segundo byte " + Integer.toHexString(model.b2Min) + "-"
          + Integer.toHexString(model.b2Max));
    }
    Gb18030Model gb = Gb18030Model.extract(Charset.forName("GB18030"));
    gb.verify();
    Files.write(dir.resolve("GB18030.gb"), gb.serialize());
    System.out.println("GB18030.gb (" + gb.cs.name() + "): " + gb.runs.size()
        + " tramos de cuatro bytes en el plano básico");
  }

  static void putChar(ByteArrayOutputStream out, char c) {
    out.write(c & 0xFF);
    out.write(c >>> 8);
  }

  /**
   * El modelo de `DoubleByte.Decoder.decode(byte[], int, int, char[])`: un
   * byte con carácter propio es ese carácter; si no, se lee el siguiente: si
   * el par tiene carácter, ese; si no, U+FFFD y, si el primero no es inicial o
   * el segundo es inicial o tiene carácter propio, el segundo se vuelve a leer
   * (malformado de longitud 1); si no, se consumen los dos. Un byte sin
   * carácter al final es U+FFFD.
   */
  static final class DoubleByteModel {
    final Charset cs;
    final char[] single = new char[256];
    final char[][] pair = new char[256][];
    int b2Min = 0x100;
    int b2Max = -1;

    DoubleByteModel(Charset cs) {
      this.cs = cs;
    }

    static DoubleByteModel extract(Charset cs) {
      DoubleByteModel m = new DoubleByteModel(cs);
      for (int b = 0; b < 256; b++) {
        String s = decode(cs, new byte[] {(byte) b});
        if (s.length() != 1) {
          throw new IllegalStateException(cs + ": byte " + b);
        }
        m.single[b] = s.charAt(0);
      }
      for (int b1 = 0; b1 < 256; b1++) {
        if (m.single[b1] != '�') {
          continue;
        }
        char[] row = new char[256];
        boolean any = false;
        for (int b2 = 0; b2 < 256; b2++) {
          String s = decode(cs, new byte[] {(byte) b1, (byte) b2});
          if (s.length() == 1 && s.charAt(0) != '�') {
            row[b2] = s.charAt(0);
            any = true;
            m.b2Min = Math.min(m.b2Min, b2);
            m.b2Max = Math.max(m.b2Max, b2);
          } else {
            row[b2] = '�';
          }
        }
        if (any) {
          m.pair[b1] = row;
        }
      }
      return m;
    }

    int leadCount() {
      int n = 0;
      for (char[] row : pair) {
        if (row != null) {
          n++;
        }
      }
      return n;
    }

    boolean isLead(int b) {
      return pair[b] != null;
    }

    String decodeModel(byte[] bytes) {
      StringBuilder sb = new StringBuilder();
      int i = 0;
      while (i < bytes.length) {
        int b1 = bytes[i++] & 0xFF;
        char c = single[b1];
        if (c == '�' && i < bytes.length) {
          int b2 = bytes[i++] & 0xFF;
          if (isLead(b1)) {
            c = pair[b1][b2];
          }
          if (c == '�' && (!isLead(b1) || isLead(b2) || single[b2] != '�')) {
            i--;
          }
        }
        sb.append(c);
      }
      return sb.toString();
    }

    void check(byte[] bytes) {
      String want = decode(cs, bytes);
      String got = decodeModel(bytes);
      if (!want.equals(got)) {
        throw new IllegalStateException(cs + ": el modelo no coincide con "
            + hex(bytes) + ": JVM " + units(want) + ", modelo " + units(got));
      }
    }

    void verify() {
      for (int b1 = 0; b1 < 256; b1++) {
        check(new byte[] {(byte) b1});
        for (int b2 = 0; b2 < 256; b2++) {
          check(new byte[] {(byte) b1, (byte) b2});
        }
      }
      for (Family f : Family.random()) {
        for (byte[] bytes : f.cases()) {
          check(bytes);
        }
      }
    }

    /**
     * Formato `.db`: b2Min, b2Max; 256 u16 LE con el carácter de cada byte
     * (U+FFFD si no tiene, también los iniciales); 256 u8 con la fila de cada
     * byte inicial (0xFF si no lo es); y las filas, de b2Min a b2Max, en u16
     * LE (U+FFFD si el par no tiene carácter).
     */
    byte[] serialize() {
      ByteArrayOutputStream out = new ByteArrayOutputStream();
      out.write(b2Min);
      out.write(b2Max);
      for (int b = 0; b < 256; b++) {
        putChar(out, single[b]);
      }
      int next = 0;
      for (int b = 0; b < 256; b++) {
        out.write(isLead(b) ? next++ : 0xFF);
      }
      for (int b = 0; b < 256; b++) {
        if (isLead(b)) {
          for (int b2 = b2Min; b2 <= b2Max; b2++) {
            putChar(out, pair[b][b2]);
          }
        }
      }
      return out.toByteArray();
    }
  }


  /**
   * El modelo de `sun.nio.cs.GB18030.Decoder` con sustitución: ASCII; 0x80 y
   * 0xFF sueltos, U+FFFD; un byte inicial al final, U+FFFD (y fin); segundo
   * byte < 0x30, U+FFFD de un byte; segundo byte 30-39: secuencia de cuatro
   * (si no caben, U+FFFD con lo que queda; tercer byte fuera de 81-FE,
   * U+FFFD de tres bytes; cuarto fuera de 30-39, U+FFFD de cuatro); segundo
   * byte 3A-3F, 7F o FF, U+FFFD de dos; si no, el par de la tabla. Las
   * secuencias de cuatro bytes del plano básico (índice lineal hasta 0x99FB)
   * van por tramos; las de 90308130 a E3329A35, a los planos 1 a 16; el
   * resto, U+FFFD.
   */
  static final class Gb18030Model {
    static final int BMP_MAX = 0x99FB;
    final Charset cs;
    final char[] pairs = new char[126 * 191];
    /** Tramos: índice lineal inicial y carácter inicial. */
    final List<int[]> runs = new ArrayList<>();

    Gb18030Model(Charset cs) {
      this.cs = cs;
    }

    static byte[] fourBytes(int off) {
      int b4 = off % 10;
      int r = off / 10;
      int b3 = r % 126;
      r /= 126;
      int b2 = r % 10;
      int b1 = r / 10;
      return new byte[] {(byte) (0x81 + b1), (byte) (0x30 + b2), (byte) (0x81 + b3), (byte) (0x30 + b4)};
    }

    static Gb18030Model extract(Charset cs) {
      Gb18030Model m = new Gb18030Model(cs);
      for (int b1 = 0x81; b1 <= 0xFE; b1++) {
        for (int b2 = 0x40; b2 <= 0xFE; b2++) {
          char c = '\uFFFD';
          if (b2 != 0x7F) {
            String s = decode(cs, new byte[] {(byte) b1, (byte) b2});
            if (s.length() != 1) {
              throw new IllegalStateException("GB18030: par " + b1 + " " + b2);
            }
            c = s.charAt(0);
          }
          m.pairs[(b1 - 0x81) * 191 + (b2 - 0x40)] = c;
        }
      }
      int prevOff = -10;
      int prevC = -10;
      for (int off = 0; off <= BMP_MAX; off++) {
        String s = decode(cs, fourBytes(off));
        if (s.length() != 1) {
          throw new IllegalStateException("GB18030: índice " + off);
        }
        int c = s.charAt(0);
        if (!(off == prevOff + 1 && c == prevC + 1)) {
          m.runs.add(new int[] {off, c});
        }
        prevOff = off;
        prevC = c;
      }
      return m;
    }

    char bmp(int off) {
      int lo = 0;
      int hi = runs.size() - 1;
      while (lo < hi) {
        int mid = (lo + hi + 1) >>> 1;
        if (runs.get(mid)[0] <= off) {
          lo = mid;
        } else {
          hi = mid - 1;
        }
      }
      int[] run = runs.get(lo);
      return (char) (run[1] + (off - run[0]));
    }

    String decodeModel(byte[] bytes) {
      StringBuilder sb = new StringBuilder();
      int n = bytes.length;
      int i = 0;
      while (i < n) {
        int b1 = bytes[i] & 0xFF;
        if (b1 < 0x80) {
          sb.append((char) b1);
          i++;
          continue;
        }
        if (b1 == 0x80 || b1 == 0xFF) {
          sb.append('\uFFFD');
          i++;
          continue;
        }
        if (n - i < 2) {
          sb.append('\uFFFD');
          break;
        }
        int b2 = bytes[i + 1] & 0xFF;
        if (b2 < 0x30) {
          sb.append('\uFFFD');
          i++;
          continue;
        }
        if (b2 <= 0x39) {
          if (n - i < 4) {
            sb.append('\uFFFD');
            break;
          }
          int b3 = bytes[i + 2] & 0xFF;
          if (b3 < 0x81 || b3 > 0xFE) {
            sb.append('\uFFFD');
            i += 3;
            continue;
          }
          int b4 = bytes[i + 3] & 0xFF;
          i += 4;
          if (b4 < 0x30 || b4 > 0x39) {
            sb.append('\uFFFD');
            continue;
          }
          int off = (((b1 - 0x81) * 10 + (b2 - 0x30)) * 126 + b3 - 0x81) * 10 + b4 - 0x30;
          if (off <= BMP_MAX) {
            sb.append(bmp(off));
          } else if (off >= 0x2E248 && off < 0x12E248) {
            sb.appendCodePoint(off - 0x1E248);
          } else {
            sb.append('\uFFFD');
          }
          continue;
        }
        i += 2;
        if (b2 == 0x7F || b2 == 0xFF || b2 < 0x40) {
          sb.append('\uFFFD');
          continue;
        }
        sb.append(pairs[(b1 - 0x81) * 191 + (b2 - 0x40)]);
      }
      return sb.toString();
    }

    void check(byte[] bytes) {
      String want = decode(cs, bytes);
      String got = decodeModel(bytes);
      if (!want.equals(got)) {
        throw new IllegalStateException(cs + ": el modelo no coincide con "
            + hex(bytes) + ": JVM " + units(want) + ", modelo " + units(got));
      }
    }

    void verify() {
      for (int b1 = 0; b1 < 256; b1++) {
        check(new byte[] {(byte) b1});
        for (int b2 = 0; b2 < 256; b2++) {
          check(new byte[] {(byte) b1, (byte) b2});
          for (int b3 = 0; b3 < 256; b3 += 17) {
            check(new byte[] {(byte) b1, (byte) b2, (byte) b3});
          }
        }
      }
      for (byte[] bytes : Family.gb4().cases()) {
        check(bytes);
      }
      for (Family f : Family.random()) {
        for (byte[] bytes : f.cases()) {
          check(bytes);
        }
      }
    }

    /**
     * Formato `.gb`: los pares (126 filas de primer byte 81-FE por 191
     * segundos bytes 40-FE, en u16 LE; el hueco de 7F es U+FFFD); el número
     * de tramos (u16 LE) y los tramos (índice lineal inicial y carácter
     * inicial, u16 LE cada uno).
     */
    byte[] serialize() {
      ByteArrayOutputStream out = new ByteArrayOutputStream();
      for (char c : pairs) {
        putChar(out, c);
      }
      putChar(out, (char) runs.size());
      for (int[] run : runs) {
        putChar(out, (char) run[0]);
        putChar(out, (char) run[1]);
      }
      return out.toByteArray();
    }
  }

  // ---------------------------------------------------------- referencia

  /** xorshift64*, el mismo generador que tests/golden.rs. */
  static final class Rng {
    long s;

    Rng(long seed) {
      s = seed;
    }

    long next() {
      s ^= s >>> 12;
      s ^= s << 25;
      s ^= s >>> 27;
      return s * 0x2545F4914F6CDD1DL;
    }

    int below(int n) {
      return (int) Long.remainderUnsigned(next(), n);
    }
  }

  /** Una familia de entradas; src/charset.rs genera exactamente las mismas. */
  static final class Family {
    final String name;
    final List<byte[]> cases;

    Family(String name, List<byte[]> cases) {
      this.name = name;
      this.cases = cases;
    }

    List<byte[]> cases() {
      return cases;
    }

    static Family single() {
      List<byte[]> c = new ArrayList<>();
      for (int b = 0; b < 256; b++) {
        c.add(new byte[] {(byte) b});
      }
      return new Family("single", c);
    }

    static Family pairs() {
      List<byte[]> c = new ArrayList<>();
      for (int b1 = 0; b1 < 256; b1++) {
        for (int b2 = 0; b2 < 256; b2++) {
          c.add(new byte[] {(byte) b1, (byte) b2});
        }
      }
      return new Family("pairs", c);
    }

    /** Todas las secuencias de cuatro bytes de GB18030 (81-FE, 30-39, 81-FE, 30-39). */
    static Family gb4() {
      List<byte[]> c = new ArrayList<>(126 * 10 * 126 * 10);
      for (int b1 = 0x81; b1 <= 0xFE; b1++) {
        for (int b2 = 0x30; b2 <= 0x39; b2++) {
          for (int b3 = 0x81; b3 <= 0xFE; b3++) {
            for (int b4 = 0x30; b4 <= 0x39; b4++) {
              c.add(new byte[] {(byte) b1, (byte) b2, (byte) b3, (byte) b4});
            }
          }
        }
      }
      return new Family("gb4", c);
    }

    /**
     * Secuencias de 1 a 12 bytes. `rand`: bytes uniformes. `high`: 3 de cada
     * 4 bytes con el bit alto. `cont`: un tercio de bytes de continuación
     * UTF-8 (80-BF), un tercio de iniciales (C0-FF) y un tercio ASCII.
     */
    static List<Family> random() {
      List<Family> out = new ArrayList<>();
      String[] names = {"rand", "high", "cont"};
      for (int k = 0; k < 3; k++) {
        Rng r = new Rng(0x5EED0001L + k);
        List<byte[]> c = new ArrayList<>();
        for (int n = 0; n < 20000; n++) {
          int len = 1 + r.below(12);
          byte[] bytes = new byte[len];
          for (int i = 0; i < len; i++) {
            long v = r.next();
            int b = (int) (v >>> 32) & 0xFF;
            if (k == 1) {
              b = Long.remainderUnsigned(v, 4) != 0 ? (b | 0x80) : (b & 0x7F);
            } else if (k == 2) {
              int m = (int) Long.remainderUnsigned(v, 3);
              b = m == 0 ? (0x80 | (b & 0x3F)) : m == 1 ? (0xC0 | (b & 0x3F)) : (b & 0x7F);
            }
            bytes[i] = (byte) b;
          }
          c.add(bytes);
        }
        out.add(new Family(names[k], c));
      }
      return out;
    }
  }

  static final long FNV_OFFSET = 0xcbf29ce484222325L;
  static final long FNV_PRIME = 0x100000001b3L;

  static long fnv(long h, int b) {
    return (h ^ (b & 0xFF)) * FNV_PRIME;
  }

  /** Hash de una salida: cada unidad UTF-16 como dos bytes (bajo, alto) y un separador FF FF. */
  static long hashString(long h, String s) {
    for (int i = 0; i < s.length(); i++) {
      char c = s.charAt(i);
      h = fnv(h, c & 0xFF);
      h = fnv(h, c >>> 8);
    }
    h = fnv(h, 0xFF);
    return fnv(h, 0xFF);
  }

  static void writeGolden(Path file, boolean exhaustive) throws IOException {
    List<Family> families = new ArrayList<>();
    families.add(Family.single());
    families.add(Family.pairs());
    families.addAll(Family.random());
    try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(file))) {
      out.println("# new String(bytes, charset) de la JVM (" + System.getProperty("java.vm.name")
          + " " + System.getProperty("java.version") + "), por familia de entradas.");
      out.println("# Lo escribe rust/qr/tools/CharsetTables.java; lo comprueba la prueba");
      out.println("# charset::tests::golden de rust/qr/src/charset.rs.");
      out.println("# <juego> <familia> <casos> <FNV-1a de 64 bits de las salidas en UTF-16>");
      for (String name : GOLDEN) {
        Charset cs = Charset.forName(name);
        for (Family f : families) {
          long h = FNV_OFFSET;
          for (byte[] bytes : f.cases()) {
            h = hashString(h, decode(cs, bytes));
          }
          out.printf(Locale.ROOT, "%s %s %d %016x%n", name, f.name, f.cases().size(), h);
        }
        if (name.equals("GB18030")) {
          long h = FNV_OFFSET;
          Family f = Family.gb4();
          for (byte[] bytes : f.cases()) {
            h = hashString(h, decode(cs, bytes));
          }
          out.printf(Locale.ROOT, "%s %s %d %016x%n", name, f.name, f.cases().size(), h);
        }
        if (exhaustive) {
          long h = FNV_OFFSET;
          byte[] bytes = new byte[3];
          for (int b1 = 0; b1 < 256; b1++) {
            for (int b2 = 0; b2 < 256; b2++) {
              for (int b3 = 0; b3 < 256; b3++) {
                bytes[0] = (byte) b1;
                bytes[1] = (byte) b2;
                bytes[2] = (byte) b3;
                h = hashString(h, decode(cs, bytes));
              }
            }
          }
          out.printf(Locale.ROOT, "%s %s %d %016x%n", name, "triples", 1 << 24, h);
        }
        System.out.println(name);
      }
    }
  }

  static String hex(byte[] bytes) {
    StringBuilder sb = new StringBuilder();
    for (byte b : bytes) {
      sb.append(String.format(Locale.ROOT, "%02x", b & 0xFF));
    }
    return sb.toString();
  }

  static String units(String s) {
    StringBuilder sb = new StringBuilder();
    for (int i = 0; i < s.length(); i++) {
      sb.append(String.format(Locale.ROOT, "%04x ", (int) s.charAt(i)));
    }
    return sb.toString().trim();
  }
}
