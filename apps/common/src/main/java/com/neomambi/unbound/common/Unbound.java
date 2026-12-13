package com.neomambi.unbound.common;

/** Nombres y constantes compartidas por las aplicaciones de Unbound OS. */
public final class Unbound {
    private Unbound() {}

    public static final String OS_NAME = "Unbound OS";

    public static final String PERMISSION_CONTROL = "com.neomambi.unbound.permission.CONTROL";

    public static final String PKG_TUNNEL = "com.neomambi.unbound.tunnel";
    public static final String PKG_SETTINGS = "com.neomambi.unbound.settings";
    public static final String PKG_MESH = "com.neomambi.unbound.mesh";

    public static final String ACTION_BIND_TUNNEL = "com.neomambi.unbound.action.BIND_TUNNEL";
    public static final String ACTION_BIND_MESH = "com.neomambi.unbound.action.BIND_MESH";
    /** Actividad del túnel que pide el consentimiento VPN del sistema. */
    public static final String ACTION_VPN_CONSENT = "com.neomambi.unbound.action.VPN_CONSENT";
    public static final String ACTION_OPEN_SETTINGS = "com.neomambi.unbound.action.OPEN_SETTINGS";
}
