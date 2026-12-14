package com.neomambi.unbound.ref.corpus;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;

/** Destino de todas las entradas: muestra la etiqueta con la que se abrió. */
public class Target extends Activity {
    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        TextView t = new TextView(this);
        t.setText(getIntent().getComponent() != null ? getIntent().getComponent().getClassName() : "");
        setContentView(t);
    }
}
