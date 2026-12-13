package com.neomambi.unbound.settings;

import android.content.Context;
import android.view.ViewGroup;
import android.widget.TextView;

/**
 * Sección de malla local en Ajustes. Se completa cuando el contrato
 * IUnboundMesh esté disponible en :common.
 */
final class MeshSection {

    private final Context context;
    private final ViewGroup container;

    MeshSection(Context context, ViewGroup container) {
        this.context = context;
        this.container = container;
    }

    void bind() {
        TextView t = new TextView(context);
        t.setText("Servicio de malla no disponible.");
        container.addView(t);
    }

    void unbind() {
        container.removeAllViews();
    }
}
