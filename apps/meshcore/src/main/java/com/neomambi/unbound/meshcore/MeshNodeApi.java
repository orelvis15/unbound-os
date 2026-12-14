// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.transport.TransportListener;
import java.util.List;

/**
 * API pública del nodo de UnboundMesh, común a {@link MeshNode} (Java, el oráculo)
 * y a {@link NativeMeshNode} (la misma lógica en Rust por JNI). Ambas cumplen el
 * mismo contrato: mismas tramas, mismos registros persistentes, mismos eventos y
 * mismas excepciones.
 */
public interface MeshNodeApi extends TransportListener, AutoCloseable {
    void addListener(MeshListener l);

    void removeListener(MeshListener l);

    String peerIdHex();

    String getIdentityUrl();

    String fingerprint();

    String sendLocal(String contactId, byte[] body, long ttlMillis) throws MeshException;

    int getMessageState(String messageId);

    void allowRelay(boolean enabled, long quotaBytes, long expiresAtMillis);

    void setBatteryLevel(int percent, boolean charging);

    boolean revokePeer(String contactId);

    void setDiscoveryEnabled(boolean enabled, long untilMillis);

    boolean isDiscoveryActive();

    int addContact(String contactUrl);

    int addContactAsNew(String contactUrl);

    boolean confirmIdentityChange(String contactId);

    List<Contact> listContacts();

    String listContactsJson();

    void purgeQueue();

    void tick();

    void shutdown();

    MeshNode.QueueStats queueStats();

    String queueStatsJson();

    /** Libera los recursos nativos (sin efecto en {@link MeshNode}). No sustituye a {@link #shutdown()}. */
    @Override
    default void close() {}
}
