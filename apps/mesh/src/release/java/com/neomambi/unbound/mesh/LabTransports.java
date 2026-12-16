// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.content.Context;
import android.os.Handler;

import com.neomambi.unbound.meshcore.transport.Transport;

import java.util.List;

/** Variante de distribución: sin adaptadores de laboratorio. */
final class LabTransports {
    private LabTransports() {}

    static String nickname(Context context) {
        return null;
    }

    static boolean canAdvertise(Context context) {
        return true;
    }

    static boolean bleAllowed(Context context) {
        return true;
    }

    static List<Transport> create(Context context, Handler handler) {
        return List.of();
    }
}
