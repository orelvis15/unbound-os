package com.neomambi.unbound.tunnel.core;

import java.util.Collections;
import java.util.List;

/** Resultado de leer los puentes que pegó la persona ({@link ServiceRuleSet#parseBridges}). */
public final class BridgeList {

    /** {@code REASON_*} de {@link com.neomambi.unbound.common.IUnboundTunnel}; 0 si se aceptan. */
    public final int reason;
    /** Línea del texto con el error, desde 1; 0 si es el texto entero o no hay error. */
    public final int line;
    /** Una línea por puente, lista para el motor; vacía con error. */
    public final List<String> lines;

    private BridgeList(int reason, int line, List<String> lines) {
        this.reason = reason;
        this.line = line;
        this.lines = Collections.unmodifiableList(lines);
    }

    static BridgeList accepted(List<String> lines) {
        return new BridgeList(0, 0, lines);
    }

    static BridgeList rejected(int reason, int line) {
        return new BridgeList(reason, line, Collections.emptyList());
    }

    public boolean ok() {
        return reason == 0;
    }

    /** Sin las líneas: los puentes no van a ningún registro. */
    @Override
    public String toString() {
        return "BridgeList{motivo=" + reason + " linea=" + line + " puentes=" + lines.size() + "}";
    }
}
