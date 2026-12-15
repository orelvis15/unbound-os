// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.mesh;

import static org.junit.Assert.assertEquals;

import android.os.BatteryManager;
import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.meshcore.ServiceRules;
import org.junit.Test;

/**
 * meshcore no depende de Android, así que copia unas constantes de la API y
 * del sistema: aquí se comprueba que siguen iguales a las originales.
 */
public class ServiceRulesConstantsTest {

    @Test
    public void sameLimitsAsTheAidl() {
        assertEquals(IUnboundMesh.MAX_BODY_BYTES, ServiceRules.MAX_BODY_BYTES);
        assertEquals(IUnboundMesh.MAX_TTL_MILLIS, ServiceRules.MAX_TTL_MILLIS);
    }

    @Test
    public void sameBatteryStatusesAsAndroid() {
        assertEquals(BatteryManager.BATTERY_STATUS_CHARGING, ServiceRules.BATTERY_STATUS_CHARGING);
        assertEquals(BatteryManager.BATTERY_STATUS_FULL, ServiceRules.BATTERY_STATUS_FULL);
    }
}
