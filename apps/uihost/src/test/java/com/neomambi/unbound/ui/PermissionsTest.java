package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertNull;

import java.nio.charset.StandardCharsets;
import org.junit.Test;

public class PermissionsTest {

    /** Mismos bytes que {@code request_permissions} en rust/ui/core. */
    @Test
    public void requestIsALengthPrefixedList() {
        byte[] args = "\u0001\u0002\u0000\u0003\u0000a.B\u0001\u0000c".getBytes(StandardCharsets.ISO_8859_1);
        assertArrayEquals(new String[] {"a.B", "c"}, Permissions.decode(args));
        assertNull("sin permisos", Permissions.decode(new byte[] {1, 0, 0}));
        assertNull("versión", Permissions.decode(new byte[] {2, 1, 0, 1, 0, 'a'}));
        assertNull("truncado", Permissions.decode(new byte[] {1, 1, 0, 5, 0, 'a'}));
        assertNull("sobra", Permissions.decode(new byte[] {1, 1, 0, 1, 0, 'a', 'b'}));
        assertNull("nombre vacío", Permissions.decode(new byte[] {1, 1, 0, 0, 0}));
    }

    /** Mismos bytes que decodifica {@code PermissionResult::decode}. */
    @Test
    public void resultCarriesEachPermissionAndItsGrant() {
        byte[] got = Permissions.encode(new String[] {"a.B", "c"}, new int[] {0, -1});
        assertArrayEquals("\u0001\u0002\u0000\u0001\u0003\u0000a.B\u0000\u0001\u0000c"
                .getBytes(StandardCharsets.ISO_8859_1), got);
        // Petición interrumpida: listas vacías.
        assertArrayEquals(new byte[] {1, 0, 0}, Permissions.encode(new String[0], new int[0]));
        assertArrayEquals(new byte[] {1, 0, 0}, Permissions.encode(null, null));
    }
}
