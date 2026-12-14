// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh.ui;

import com.neomambi.unbound.mesh.MeshScreens;
import com.neomambi.unbound.ui.PlatformAction;
import com.neomambi.unbound.ui.PlatformSource;
import com.neomambi.unbound.ui.UnboundActivity;

import java.util.Map;

/**
 * Pantallas de la malla en Rust ({@code rust/apps/mesh}, biblioteca
 * {@code unbound_app_mesh}): misma app y mismo servicio que las pantallas Java.
 */
public final class MeshUiActivity extends UnboundActivity {

    @Override
    protected Map<String, PlatformSource> sources() {
        return MeshBridge.sources();
    }

    @Override
    protected Map<String, PlatformAction> actions() {
        return MeshBridge.actions(MeshScreens::startService, MeshScreens::decodeImage);
    }
}
