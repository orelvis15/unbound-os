package com.neomambi.unbound.tunnel.core;

import java.security.SecureRandom;
import java.util.Random;

/**
 * Direcciones internas de la interfaz del túnel: la propia en IPv4 e IPv6 y
 * la del resolvedor virtual en cada familia.
 *
 * <p>No salen del teléfono mientras el túnel funciona, pero Android las usa
 * como servidores DNS de la red VPN y, si la VPN cae de golpe, el resolvedor
 * del sistema (exento del bloqueo) aún intenta DNS sobre TLS hacia ellas por
 * la red física: unos SYN sin datos (docs/ESTADO.md, riesgos). Con
 * direcciones fijas esos SYN identificaban Unbound OS en cualquier red; con
 * unas fijas por instalación identificarían el teléfono. Por eso se eligen al
 * azar cada vez que arranca el proceso del túnel y solo viven en memoria.
 *
 * <p>IPv6: un prefijo ULA {@code fdXX:XXXX:XXXX::/48} con identificador global
 * de 40 bits al azar (RFC 4193, §3.2). IPv4: una {@code 10.A.B.0/24} con
 * {@code A} entre 16 y 254 (fuera de 10.0.0.0/12, donde caen el emulador y
 * muchos routers domésticos) y {@code B} libre. En las dos, la interfaz es
 * {@code .2}/{@code ::2} y el resolvedor {@code .53}/{@code ::53}.
 */
public final class TunAddresses {

    /** Octetos al azar que necesita {@link #fromSeed}: 5 del prefijo ULA y 2 de IPv4. */
    public static final int SEED_BYTES = 7;

    /**
     * Direcciones de referencia: las de la documentación, las pruebas y las
     * firmas de {@link EngineConfig} sin direcciones.
     */
    public static final TunAddresses FIXED = new TunAddresses(
            EngineConfig.TUN_IPV4, EngineConfig.TUN_IPV6, EngineConfig.TUN_DNS_V4, EngineConfig.TUN_DNS_V6);

    public final String ipv4;
    public final String ipv6;
    public final String dnsV4;
    public final String dnsV6;

    public TunAddresses(String ipv4, String ipv6, String dnsV4, String dnsV6) {
        this.ipv4 = ipv4;
        this.ipv6 = ipv6;
        this.dnsV4 = dnsV4;
        this.dnsV6 = dnsV6;
    }

    /** Unas direcciones nuevas al azar, con {@link SecureRandom}. */
    public static TunAddresses random() {
        return random(new SecureRandom());
    }

    public static TunAddresses random(Random r) {
        byte[] seed = new byte[SEED_BYTES];
        r.nextBytes(seed);
        return fromSeed(seed);
    }

    /** Las direcciones que salen de {@code seed} ({@link #SEED_BYTES} octetos). */
    public static TunAddresses fromSeed(byte[] seed) {
        if (seed == null || seed.length != SEED_BYTES) {
            throw new IllegalArgumentException("se esperan " + SEED_BYTES + " octetos");
        }
        // Grupos de 16 bits en hexadecimal sin ceros a la izquierda (RFC 5952).
        String prefix = Integer.toHexString(0xfd00 | u(seed[0])) + ":"
                + Integer.toHexString(u(seed[1]) << 8 | u(seed[2])) + ":"
                + Integer.toHexString(u(seed[3]) << 8 | u(seed[4])) + "::";
        String net = "10." + (16 + u(seed[5]) % 239) + "." + u(seed[6]) + ".";
        return new TunAddresses(net + "2", prefix + "2", net + "53", prefix + "53");
    }

    private static int u(byte b) {
        return b & 0xff;
    }

    @Override
    public String toString() {
        return ipv4 + " " + ipv6 + " dns " + dnsV4 + " " + dnsV6;
    }
}
