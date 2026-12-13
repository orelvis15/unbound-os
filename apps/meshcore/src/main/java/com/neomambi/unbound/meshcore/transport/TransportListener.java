// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.transport;

/** Eventos que un transporte entrega al nodo de malla (desde cualquier hilo). */
public interface TransportListener {
    void onLinkUp(Link link);

    void onLinkDown(String linkId);

    void onFrame(String linkId, byte[] frame);
}
