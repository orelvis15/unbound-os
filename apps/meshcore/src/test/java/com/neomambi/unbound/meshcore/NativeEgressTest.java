// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.util.Clock;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BiFunction;

import org.junit.After;
import org.junit.Assume;
import org.junit.Before;
import org.junit.Test;

/**
 * {@link NativeEgress} con dos nodos nativos que se conocen, unidos por un enlace en
 * memoria: las tramas cruzan JNI desde los hilos del conductor.
 */
public class NativeEgressTest {

    private NativeMeshNode client;
    private NativeMeshNode gateway;
    private NativeEgress clientEgress;
    private NativeEgress gatewayEgress;
    /** Lo que hace la pasarela con cada petición: (fd, puerto) → código. */
    private final AtomicReference<BiFunction<Integer, Integer, Integer>> relay =
            new AtomicReference<>((fd, port) -> NativeEgress.NOT_RELAY);

    @Before
    public void setUp() throws Exception {
        Impl.assumeNative();
        client = new NativeMeshNode(new MeshConfig(), new MemoryStore(), Clock.SYSTEM, RandomSource.secure());
        gateway = new NativeMeshNode(new MeshConfig(), new MemoryStore(), Clock.SYSTEM, RandomSource.secure());
        // Contactos verificados en los dos sentidos (QR leído).
        assertEquals(MeshNode.ADD_OK, client.addContact(gateway.getIdentityUrl()));
        assertEquals(MeshNode.ADD_OK, gateway.addContact(client.getIdentityUrl()));
        AtomicReference<NativeEgress> toGateway = new AtomicReference<>();
        AtomicReference<NativeEgress> toClient = new AtomicReference<>();
        clientEgress = new NativeEgress(client, new NativeEgress.Host() {
            @Override
            public void send(String link, byte[] frame) {
                assertTrue(toGateway.get().onFrame("from-client", frame));
            }

            @Override
            public int relay(int fd, String ip, int port) {
                return NativeEgress.DENIED;
            }
        });
        gatewayEgress = new NativeEgress(gateway, new NativeEgress.Host() {
            @Override
            public void send(String link, byte[] frame) {
                assertTrue(toClient.get().onFrame("from-gateway", frame));
            }

            @Override
            public int relay(int fd, String ip, int port) {
                assertEquals("192.0.2.7", ip);
                return relay.get().apply(fd, port);
            }
        });
        toGateway.set(gatewayEgress);
        toClient.set(clientEgress);
        assertTrue(clientEgress.linkUp("from-gateway", 512));
        assertTrue(gatewayEgress.linkUp("from-client", 512));
        gatewayEgress.setShare(true, 1L << 30, Long.MAX_VALUE);
    }

    @After
    public void tearDown() {
        for (AutoCloseable c : new AutoCloseable[] {clientEgress, gatewayEgress, client, gateway}) {
            try {
                if (c != null) c.close();
            } catch (Exception ignored) {
                // ya cerrado
            }
        }
    }

    @Test
    public void theGatewayRefusalReachesTheClient() {
        assertEquals(-NativeEgress.NOT_RELAY, clientEgress.connect("192.0.2.7", 9001));
        assertTrue(gatewayEgress.statsJson().contains("\"streams\":0"));
    }

    @Test
    public void notSharingIsDenied() {
        gatewayEgress.setShare(false, 0, 0);
        assertEquals(-NativeEgress.DENIED, clientEgress.connect("192.0.2.7", 9001));
    }

    @Test
    public void aLinkThatCannotCarryFullFramesIsNotUsed() {
        clientEgress.linkDown("from-gateway");
        assertFalse(clientEgress.linkUp("from-gateway", 100));
        assertEquals(-NativeEgress.NO_GATEWAY, clientEgress.connect("192.0.2.7", 9001));
    }

    @Test
    public void meshPacketsAreLeftForTheNode() {
        assertFalse(clientEgress.onFrame("from-gateway", new byte[] {2, 0, 0, 0}));
        assertFalse(clientEgress.onFrame("from-gateway", new byte[0]));
    }

    @Test
    public void badTargetsAreRejectedBeforeTheMesh() {
        assertEquals(-NativeEgress.PROTOCOL, clientEgress.connect("no-es-una-ip", 9001));
        assertEquals(-NativeEgress.PROTOCOL, clientEgress.connect("192.0.2.7", 0));
        assertEquals(-NativeEgress.PROTOCOL, clientEgress.connect("192.0.2.7", 70000));
    }

    @Test
    public void bytesGoBothWaysThroughTheGateway() throws Exception {
        // En la JVM no hay ParcelFileDescriptor: se abren los descriptores por /dev/fd.
        Assume.assumeTrue(new File("/dev/fd/0").exists());
        relay.set((fd, port) -> {
            Thread t = new Thread(() -> {
                try (InputStream in = new FileInputStream("/dev/fd/" + fd);
                     OutputStream out = new FileOutputStream("/dev/fd/" + fd)) {
                    byte[] buf = new byte[4096];
                    int n;
                    while ((n = in.read(buf)) > 0) {
                        for (int i = 0; i < n; i++) buf[i] = (byte) Character.toUpperCase(buf[i]);
                        out.write(buf, 0, n);
                    }
                } catch (Exception e) {
                    // el cliente cerró
                }
            });
            t.setDaemon(true);
            t.start();
            return NativeEgress.OK;
        });
        int fd = clientEgress.connect("192.0.2.7", 9001);
        assertTrue("código " + fd, fd >= 0);
        try (InputStream in = new FileInputStream("/dev/fd/" + fd);
             OutputStream out = new FileOutputStream("/dev/fd/" + fd)) {
            out.write("hola, guardia".getBytes("UTF-8"));
            out.flush();
            byte[] back = new byte[13];
            int got = 0;
            long end = System.currentTimeMillis() + 10_000;
            while (got < back.length && System.currentTimeMillis() < end) {
                int n = in.read(back, got, back.length - got);
                if (n < 0) fail("cerrado tras " + got + " bytes");
                got += n;
            }
            assertArrayEquals("HOLA, GUARDIA".getBytes("UTF-8"), back);
        }
        String stats = gatewayEgress.statsJson();
        assertTrue(stats, stats.contains("\"used_bytes\":26"));
    }

    @Test
    public void closedEgressRefusesCalls() {
        clientEgress.close();
        clientEgress.close();
        try {
            clientEgress.connect("192.0.2.7", 9001);
            fail();
        } catch (IllegalStateException expected) {
            assertTrue(expected.getMessage().contains("NativeEgress"));
        }
    }
}
