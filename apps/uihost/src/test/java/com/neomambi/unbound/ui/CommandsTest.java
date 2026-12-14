package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.junit.Test;

/** Decodificador frente al lote de referencia de rust/ui/core (patch.rs). */
public class CommandsTest {

    /** Registra lo decodificado como texto comparable. */
    static final class Recorder implements Commands.Sink {
        final List<String> log = new ArrayList<>();
        final List<Commands.Props> props = new ArrayList<>();

        @Override
        public void batchStart(long version) {
            log.add("batch " + version);
        }

        @Override
        public void create(long id, long parent, int kind, Commands.Props p) {
            log.add("create " + Long.toHexString(id) + " in " + Long.toHexString(parent) + " kind " + kind);
            props.add(p);
        }

        @Override
        public void update(long id, Commands.Props p) {
            log.add("update " + Long.toHexString(id));
            props.add(p);
        }

        @Override
        public void remove(long id) {
            log.add("remove " + Long.toHexString(id));
        }

        @Override
        public void order(long parent, long[] children) {
            StringBuilder sb = new StringBuilder("order " + Long.toHexString(parent) + " [");
            for (long c : children) {
                sb.append(' ').append(Long.toHexString(c));
            }
            log.add(sb.append(" ]").toString());
        }

        @Override
        public void layout() {
            log.add("layout");
        }

        @Override
        public void subscribe(long id, String source, byte[] args) {
            log.add("subscribe " + id + " " + source + " " + Arrays.toString(args));
        }

        @Override
        public void unsubscribe(long id) {
            log.add("unsubscribe " + id);
        }

        @Override
        public void call(long id, String target, byte[] args) {
            log.add("call " + id + " " + target + " " + Arrays.toString(args));
        }

        @Override
        public void appearance(int theme, float textScale, int direction) {
            log.add("appearance " + theme + " " + textScale + " " + direction);
        }

        @Override
        public void composeError(String message) {
            log.add("error " + message);
        }

        @Override
        public void backHandler(boolean enabled) {
            log.add("back " + enabled);
        }

        @Override
        public void relayout() {
            log.add("relayout");
        }
    }

    static byte[] golden() throws Exception {
        String path = System.getProperty("unbound.patchGolden");
        String hex = Files.readString(Path.of(path)).trim();
        byte[] out = new byte[hex.length() / 2];
        for (int i = 0; i < out.length; i++) {
            out[i] = (byte) Integer.parseInt(hex.substring(2 * i, 2 * i + 2), 16);
        }
        return out;
    }

    @Test
    public void goldenBatchDecodesLikeRust() throws Exception {
        byte[] b = golden();
        Recorder r = new Recorder();
        Commands.readBatch(b, 0, b.length, r);
        assertEquals(
                List.of(
                        "batch 7",
                        "create 1 in 0 kind " + Commands.KIND_COLUMN,
                        "create 300000002 in 1 kind " + Commands.KIND_BUTTON,
                        "create 100000003 in 1 kind " + Commands.KIND_IMAGE,
                        "order 1 [ 300000002 ]",
                        "order 0 [ 1 ]",
                        "update 300000002",
                        "remove 300000002",
                        "layout"),
                r.log);

        Commands.Props column = r.props.get(0);
        assertTrue(column.has(Commands.Props.BACKGROUND));
        assertEquals(Integer.valueOf(0xff102030), column.background);
        assertEquals(-1, column.backgroundRole);
        // ColorRole::OnPrimaryContainer = 3.
        assertNull(column.color);
        assertEquals(3, column.colorRole);
        assertEquals(8.5f, column.cornerRadius, 0f);
        assertTrue(column.selectableGroup);
        assertFalse(column.has(Commands.Props.TEXT));
        assertTrue(column.has(Commands.Props.PANE_TITLE));
        assertEquals(Commands.Props.PANE_NONE, column.paneTitleKind);

        Commands.Props button = r.props.get(1);
        assertEquals("Sumar ñ ✓", button.text);
        assertEquals(2, button.style);
        assertTrue(button.clickable);
        assertEquals("add", button.testTag);
        assertTrue(button.has(Commands.Props.DESCRIPTION));
        assertNull(button.description);
        assertEquals(2, button.maxLines);
        assertEquals("Escribe…", button.hint);
        // Sentences, sin autocorrección, Email, Send y una línea.
        assertEquals(3, Commands.Keyboard.capitalization(button.keyboard));
        assertFalse(Commands.Keyboard.autoCorrect(button.keyboard));
        assertEquals(6, Commands.Keyboard.type(button.keyboard));
        assertEquals(4, Commands.Keyboard.imeAction(button.keyboard));
        assertTrue(Commands.Keyboard.singleLine(button.keyboard));
        assertTrue(button.imeHandler);
        assertEquals(Commands.Props.BUTTON_TEXT, button.buttonStyle);
        assertEquals(Commands.Props.PANE_TEXT, button.paneTitleKind);
        assertEquals("Diálogo", button.paneTitle);
        assertTrue(button.longClickable);
        assertEquals("Añadir a favoritas", button.longClickLabel);
        assertFalse(button.has(Commands.Props.IMAGE));

        Commands.Props image = r.props.get(2);
        assertEquals("app:com.example/.Main#0", image.image);
        assertTrue(image.has(Commands.Props.LONG_CLICK_LABEL));
        assertNull(image.longClickLabel);

        Commands.Props update = r.props.get(3);
        assertTrue(update.has(Commands.Props.ENABLED));
        assertFalse(update.enabled);
        assertTrue(update.checked);
        assertTrue(update.heading);
        assertTrue(update.liveRegion);
        assertTrue(update.has(Commands.Props.COLOR));
        assertNull(update.color);
        assertTrue(update.has(Commands.Props.MONOSPACE));
        assertTrue(update.monospace);
        assertEquals(Commands.Props.PANE_DIALOG, update.paneTitleKind);
        assertNull(update.paneTitle);
        assertTrue(update.has(Commands.Props.IMAGE));
        assertNull(update.image);
    }

    /** Órdenes 7 y 8 tal como las escribe commands.rs (back_and_relayout_are_one_byte_commands). */
    @Test
    public void backAndRelayoutCommands() throws Exception {
        byte[] b = {'U', 'B', 'C', '1', 3, 0, 0, 0, 7, 1, 8, 7, 0};
        Recorder r = new Recorder();
        Commands.read(b, r);
        assertEquals(List.of("back true", "relayout", "back false"), r.log);
        byte[] bad = {'U', 'B', 'C', '1', 1, 0, 0, 0, 7, 2};
        assertThrows(Commands.FormatException.class, () -> Commands.read(bad, new Recorder()));
    }

    static void u32(ByteArrayOutputStream o, int v) {
        o.write(v);
        o.write(v >>> 8);
        o.write(v >>> 16);
        o.write(v >>> 24);
    }

    static void u64(ByteArrayOutputStream o, long v) {
        for (int i = 0; i < 8; i++) {
            o.write((int) (v >>> (8 * i)));
        }
    }

    static void str(ByteArrayOutputStream o, String s) {
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        u32(o, b.length);
        o.write(b, 0, b.length);
    }

    @Test
    public void envelopeCarriesBatchesAndSubscriptionsInOrder() throws Exception {
        byte[] batch = golden();
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        o.write('U');
        o.write('B');
        o.write('C');
        o.write('1');
        u32(o, 4);
        o.write(2);
        u64(o, 1);
        str(o, "unbound.tunnel.status");
        u32(o, 2);
        o.write(9);
        o.write(8);
        o.write(1);
        u32(o, batch.length);
        o.write(batch, 0, batch.length);
        o.write(3);
        u64(o, 1);
        o.write(4);
        str(o, "clave repetida");
        Recorder r = new Recorder();
        Commands.read(o.toByteArray(), r);
        assertEquals("subscribe 1 unbound.tunnel.status [9, 8]", r.log.get(0));
        assertEquals("batch 7", r.log.get(1));
        assertEquals("unsubscribe 1", r.log.get(r.log.size() - 2));
        assertEquals("error clave repetida", r.log.get(r.log.size() - 1));
    }

    @Test
    public void truncatedOrPaddedInputIsRejected() throws Exception {
        byte[] b = golden();
        for (int cut : new int[] {0, 3, 4, 12, 16, b.length - 1}) {
            byte[] t = Arrays.copyOf(b, cut);
            assertThrows(Commands.FormatException.class, () -> Commands.readBatch(t, 0, t.length, new Recorder()));
        }
        byte[] extra = Arrays.copyOf(b, b.length + 1);
        assertThrows(Commands.FormatException.class, () -> Commands.readBatch(extra, 0, extra.length, new Recorder()));
        byte[] bad = b.clone();
        bad[0] = 'X';
        assertThrows(Commands.FormatException.class, () -> Commands.readBatch(bad, 0, bad.length, new Recorder()));
        Commands.read(null, new Recorder());
        assertArrayEquals(new byte[0], new byte[0]);
    }

    /** Orden 6 tal como la escribe commands.rs (prueba a_call_is_one_command_with_its_id_target_and_args). */
    @Test
    public void callCommand() throws Exception {
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        o.write('U');
        o.write('B');
        o.write('C');
        o.write('1');
        u32(o, 1);
        o.write(6);
        u64(o, 7);
        str(o, "unbound.tunnel.setMode");
        u32(o, 1);
        o.write(1);
        Recorder r = new Recorder();
        Commands.read(o.toByteArray(), r);
        assertEquals(List.of("call 7 unbound.tunnel.setMode [1]"), r.log);
        byte[] cut = Arrays.copyOf(o.toByteArray(), o.size() - 1);
        assertThrows(Commands.FormatException.class, () -> Commands.read(cut, new Recorder()));
    }

    /** Orden 5 tal como la escribe commands.rs (prueba envelope_layout_matches_the_java_decoder). */
    @Test
    public void appearanceCommand() throws Exception {
        java.nio.ByteBuffer b = java.nio.ByteBuffer.allocate(4 + 4 + 1 + 1 + 4 + 1)
                .order(java.nio.ByteOrder.LITTLE_ENDIAN);
        b.put(new byte[] {'U', 'B', 'C', '1'}).putInt(1).put((byte) 5).put((byte) 2).putFloat(1.25f).put((byte) 2);
        Recorder r = new Recorder();
        Commands.read(b.array(), r);
        org.junit.Assert.assertEquals(List.of("appearance 2 1.25 2"), r.log);
        // Valores fuera de rango: el lote entero se rechaza.
        b.put(9, (byte) 7);
        org.junit.Assert.assertThrows(Commands.FormatException.class, () -> Commands.read(b.array(), new Recorder()));
    }
}
