package com.neomambi.unbound.tunnel.core;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.security.PublicKey;
import java.util.Map;

/**
 * Paquetes firmados de net/config/tests/vectors (generados con
 * tests/lab/bundle/make_bundle.py y una clave de usar y tirar). La ruta llega
 * en la propiedad {@code unbound.vectors} (build.gradle.kts).
 */
final class BundleVectors {

    /** Emitidos el 2026-12-13; el más corto vence al día siguiente. */
    static final long NOW = 1_797_223_820L + 3600;
    static final String[] NAMES = {"basic.unbound", "full.unbound", "bridges.unbound"};

    private BundleVectors() {}

    static Path dir() {
        String d = System.getProperty("unbound.vectors");
        return d != null ? Paths.get(d) : Paths.get("../../net/config/tests/vectors");
    }

    static byte[] read(String name) {
        try {
            return Files.readAllBytes(dir().resolve(name));
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    static String[] trustedEntries() {
        return new String(read("trusted_keys.txt"), StandardCharsets.UTF_8).trim().split("\n");
    }

    static Map<String, PublicKey> trusted() {
        return ConfigBundle.parseTrustedKeys(trustedEntries());
    }
}
