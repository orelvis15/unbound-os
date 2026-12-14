package com.neomambi.unbound.settings.ui;

import com.neomambi.unbound.ui.PlatformSource;
import com.neomambi.unbound.ui.UnboundActivity;

import java.util.Map;

/** APP-1: la pantalla es rust/apps/settings; aquí solo se declaran sus fuentes. */
public final class StatusActivity extends UnboundActivity {

    @Override
    protected Map<String, PlatformSource> sources() {
        return Map.of(TunnelStatusSource.NAME, new TunnelStatusSource());
    }
}
