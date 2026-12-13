// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.transport;

/**
 * Transporte físico. La app Android implementa uno con BLE GATT (UUID de servicio
 * a7c1e3d4-9b2f-4e5a-8c6b-1d2e3f4a5b6c, TX ...6d NOTIFY, RX ...6e WRITE) y otro TCP
 * para el laboratorio con {@link LengthPrefixedFraming}. El transporte no conoce el
 * protocolo: solo enlaces y tramas.
 */
public interface Transport {
    void start(TransportListener listener);

    void stop();
}
