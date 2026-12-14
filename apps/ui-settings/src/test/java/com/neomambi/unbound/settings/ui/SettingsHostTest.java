package com.neomambi.unbound.settings.ui;

import static org.junit.Assert.assertArrayEquals;

import org.junit.Test;

/** Bytes que decodifica rust/apps/settings (`setup` y `mesh`). */
public class SettingsHostTest {

    @Test
    public void setupIsVersionThenFlag() {
        assertArrayEquals(new byte[] {1, 0}, SetupState.encode(false));
        assertArrayEquals(new byte[] {1, 1}, SetupState.encode(true));
    }

    @Test
    public void meshSummaryLayout() {
        assertArrayEquals(new byte[] {1, 1, 0}, MeshSummarySource.unavailable(true));
        assertArrayEquals(new byte[] {1, 0, 0}, MeshSummarySource.unavailable(false));
        assertArrayEquals(new byte[] {
            1, 1, 1,
            2, 0, 0, 0,
            3, 0, 0, 0,
            4, 0, 0, 0,
            0, 8, 0, 0, 0, 0, 0, 0,
            1,
        }, MeshSummarySource.summary(true, 2, 3, 4, 2048, true));
    }

    /** Sin servicio o con uno que falla: no disponible. */
    @Test
    public void unreadableServiceIsUnavailable() {
        assertArrayEquals(new byte[] {1, 1, 0}, MeshSummarySource.read(null, true));
    }
}
