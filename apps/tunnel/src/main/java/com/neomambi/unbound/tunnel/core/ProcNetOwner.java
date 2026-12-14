package com.neomambi.unbound.tunnel.core;

import java.io.BufferedReader;
import java.io.FileReader;
import java.io.IOException;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.util.Arrays;

/**
 * Dueño (UID) de una conexión en Android 8–9, que no tienen
 * {@code ConnectivityManager.getConnectionOwnerUid} (API 29). En esas
 * versiones las apps todavía pueden leer {@code /proc/net/{tcp,tcp6,udp,udp6}};
 * Android 10 cerró ese acceso y trajo la API.
 *
 * <p>Formato de cada línea: {@code sl local rem st tx:rx tr:when retrnsmt uid ...},
 * con direcciones en hexadecimal por palabras de 32 bits en el orden de bytes
 * del núcleo (little-endian en todos los Android: ARM y x86) y puertos en
 * hexadecimal normal. Los sockets de doble pila aparecen en tcp6 con la
 * dirección IPv4 mapeada ({@code ::ffff:a.b.c.d}).
 *
 * <p>{@link NativeProcNetOwner} es la misma búsqueda en Rust (net/policy).
 */
public final class ProcNetOwner {

    private static final int UID_FIELD = 7;

    private ProcNetOwner() {}

    /** UID dueño de la conexión, o -1 si no aparece o no se puede leer. */
    public static int lookup(int ipProtocol, InetAddress local, int localPort,
                             InetAddress remote, int remotePort) {
        return lookup("/", ipProtocol, local, localPort, remote, remotePort);
    }

    /** Igual que {@link #lookup(int, InetAddress, int, InetAddress, int)} bajo otra raíz (pruebas). */
    static int lookup(String root, int ipProtocol, InetAddress local, int localPort,
                      InetAddress remote, int remotePort) {
        String base = ipProtocol == 6 ? root + "proc/net/tcp" : ipProtocol == 17 ? root + "proc/net/udp" : null;
        if (base == null) {
            return -1;
        }
        byte[] l = mapped(local);
        byte[] r = mapped(remote);
        // Las conexiones IPv4 pueden estar en cualquiera de los dos ficheros.
        String[] files = local instanceof Inet4Address
                ? new String[] {base, base + "6"} : new String[] {base + "6"};
        for (String f : files) {
            try (BufferedReader in = new BufferedReader(new FileReader(f))) {
                int uid = find(in, l, localPort, r, remotePort, ipProtocol == 17);
                if (uid >= 0) {
                    return uid;
                }
            } catch (IOException | SecurityException e) {
                // fichero ausente o no legible: seguir con el otro
            }
        }
        return -1;
    }

    /**
     * Busca la conexión en un fichero ya abierto. En UDP también vale un socket
     * sin conectar (remoto 0.0.0.0:0) ligado a ese puerto local.
     */
    static int find(BufferedReader in, byte[] local, int localPort, byte[] remote, int remotePort,
                    boolean allowUnconnected) throws IOException {
        String line = in.readLine(); // cabecera
        int unconnected = -1;
        while ((line = in.readLine()) != null) {
            String[] f = line.trim().split("\\s+");
            if (f.length <= UID_FIELD) {
                continue;
            }
            try {
                int lp = port(f[1]);
                if (lp != localPort) {
                    continue;
                }
                byte[] la = address(f[1]);
                byte[] ra = address(f[2]);
                int rp = port(f[2]);
                int uid = Integer.parseInt(f[UID_FIELD]);
                if (Arrays.equals(la, local) && Arrays.equals(ra, remote) && rp == remotePort) {
                    return uid;
                }
                if (allowUnconnected && rp == 0 && isAny(ra) && (isAny(la) || Arrays.equals(la, local))) {
                    unconnected = uid;
                }
            } catch (IllegalArgumentException e) {
                // línea con formato inesperado
            }
        }
        return unconnected;
    }

    /** "0100007F:1F90" → 16 bytes (IPv4 como ::ffff:a.b.c.d). */
    static byte[] address(String field) {
        int colon = field.indexOf(':');
        if (colon < 0) {
            throw new IllegalArgumentException(field);
        }
        String hex = field.substring(0, colon);
        if (hex.length() != 8 && hex.length() != 32) {
            throw new IllegalArgumentException(field);
        }
        byte[] raw = new byte[hex.length() / 2];
        for (int w = 0; w < hex.length() / 8; w++) {
            long word = Long.parseLong(hex.substring(w * 8, w * 8 + 8), 16);
            for (int b = 0; b < 4; b++) {
                raw[w * 4 + b] = (byte) (word >>> (8 * b));
            }
        }
        return raw.length == 4 ? mapped(raw) : raw;
    }

    static int port(String field) {
        int colon = field.indexOf(':');
        if (colon < 0) {
            throw new IllegalArgumentException(field);
        }
        return Integer.parseInt(field.substring(colon + 1), 16);
    }

    static byte[] mapped(InetAddress a) {
        byte[] b = a.getAddress();
        return b.length == 4 ? mapped(b) : b;
    }

    private static byte[] mapped(byte[] v4) {
        byte[] m = new byte[16];
        m[10] = (byte) 0xff;
        m[11] = (byte) 0xff;
        System.arraycopy(v4, 0, m, 12, 4);
        return m;
    }

    private static boolean isAny(byte[] a) {
        for (int i = 0; i < a.length; i++) {
            // 0.0.0.0 mapeado (::ffff:0.0.0.0) o :: (todo ceros)
            if (a[i] != 0 && !(i == 10 || i == 11)) {
                return false;
            }
        }
        return true;
    }
}
