package com.neomambi.unbound.tunnel.core;

import java.net.InetAddress;

/** {@link ProcNetOwner} en Rust (net/policy, {@code procnet}): mismo resultado línea a línea. */
public final class NativeProcNetOwner {

    private NativeProcNetOwner() {}

    /** UID dueño de la conexión, o -1 si no aparece o no se puede leer. */
    public static int lookup(int ipProtocol, InetAddress local, int localPort,
                             InetAddress remote, int remotePort) {
        return lookup("/", ipProtocol, local, localPort, remote, remotePort);
    }

    static int lookup(String root, int ipProtocol, InetAddress local, int localPort,
                      InetAddress remote, int remotePort) {
        return NativeCore.procNetLookup(root, ipProtocol, raw(local), localPort, raw(remote), remotePort);
    }

    /** Igual que {@code ProcNetOwner.find} sobre el texto completo del fichero. */
    static int find(String text, byte[] local, int localPort, byte[] remote, int remotePort,
                    boolean allowUnconnected) {
        return NativeCore.procNetFind(text, local, localPort, remote, remotePort, allowUnconnected);
    }

    static byte[] address(String field) {
        byte[] a = NativeCore.procNetAddress(field);
        if (a == null) {
            throw new IllegalArgumentException(field);
        }
        return a;
    }

    static int port(String field) {
        long p = NativeCore.procNetPort(field);
        if (p == Long.MIN_VALUE) {
            throw new IllegalArgumentException(field);
        }
        return (int) p;
    }

    private static byte[] raw(InetAddress a) {
        return a == null ? null : a.getAddress();
    }
}
