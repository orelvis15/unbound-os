package com.neomambi.unbound.settings.ui;

import android.app.Activity;
import android.content.Intent;

import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.ui.PlatformAction;
import com.neomambi.unbound.ui.PlatformSource;
import com.neomambi.unbound.ui.UnboundActivity;

import java.util.HashMap;
import java.util.Map;
import java.util.function.Function;

/**
 * APP-1, APP-6 y APP-8: la pantalla es rust/apps/settings; aquí solo se
 * declaran sus fuentes, órdenes y las pantallas que puede abrir.
 */
public final class StatusActivity extends UnboundActivity {

    /** Consentimiento VPN del túnel, con resultado (asistente). */
    static final String LAUNCH_CONSENT = "consent";

    @Override
    protected Map<String, PlatformSource> sources() {
        return Map.of(
                TunnelStatusSource.NAME, new TunnelStatusSource(),
                SetupState.SOURCE, new SetupState(),
                MeshSummarySource.SOURCE, new MeshSummarySource());
    }

    @Override
    protected Map<String, PlatformAction> actions() {
        Map<String, PlatformAction> all = new HashMap<>(TunnelActions.all());
        all.put(SetupState.DONE, SetupState.doneAction());
        all.put(MeshSummarySource.OPEN, MeshSummarySource.openAction());
        all.put(MeshSummarySource.ALLOW_EGRESS, MeshSummarySource.allowEgressAction());
        return all;
    }

    @Override
    protected Map<String, Function<Activity, Intent>> launchers() {
        return Map.of(LAUNCH_CONSENT, a -> new Intent(Unbound.ACTION_VPN_CONSENT).setPackage(Unbound.PKG_TUNNEL));
    }
}
