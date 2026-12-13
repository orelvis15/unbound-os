package com.neomambi.unbound.common;

import com.neomambi.unbound.common.TunnelStatus;

/** Notificación de cambios de estado verificados del túnel. */
oneway interface IUnboundTunnelListener {
    void onStatus(in TunnelStatus status);
}
