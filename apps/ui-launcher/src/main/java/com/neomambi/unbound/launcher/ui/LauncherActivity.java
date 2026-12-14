package com.neomambi.unbound.launcher.ui;

import com.neomambi.unbound.ui.ImageSource;
import com.neomambi.unbound.ui.PlatformAction;
import com.neomambi.unbound.ui.PlatformSource;
import com.neomambi.unbound.ui.UnboundActivity;
import java.util.Map;

/**
 * APP-5: lanzador opcional. La lista, el orden, la búsqueda y los favoritos
 * son de rust/apps/launcher; aquí solo se registran las capacidades de
 * Android que la app pide por nombre.
 */
public final class LauncherActivity extends UnboundActivity {

    @Override
    protected Map<String, PlatformSource> sources() {
        return Map.of(Apps.SOURCE, new Apps());
    }

    @Override
    protected Map<String, PlatformAction> actions() {
        return Launch.all();
    }

    @Override
    protected Map<String, ImageSource> images() {
        return Map.of(Apps.ICON_SCHEME, new Apps.Icons());
    }
}
