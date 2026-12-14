package com.neomambi.unbound.tunnel;

import android.app.Service;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.VpnService;
import android.os.Binder;
import android.os.IBinder;
import android.os.Process;
import android.os.SystemClock;
import android.util.Log;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.IUnboundTunnelListener;
import com.neomambi.unbound.common.TunnelStatus;
import com.neomambi.unbound.tunnel.core.ConfigBundle;
import com.neomambi.unbound.tunnel.core.TunnelController;

import java.security.SecureRandom;

/**
 * Servicio Binder de control (§4). Además del permiso de firma del manifiesto,
 * cada operación comprueba que el llamante comparte firma con este paquete y
 * pertenece al mismo usuario.
 */
public final class ControlService extends Service {

    private static final long NONCE_TTL_MS = 120_000;

    private final SecureRandom random = new SecureRandom();
    private long nonce;
    private long nonceExpires;

    @Override
    public IBinder onBind(Intent intent) {
        return binder;
    }

    private void enforceCaller() {
        int uid = Binder.getCallingUid();
        if (uid == Process.myUid()) {
            return;
        }
        if (uid / 100000 != Process.myUid() / 100000) {
            throw new SecurityException("otro usuario");
        }
        if (getPackageManager().checkSignatures(uid, Process.myUid()) != PackageManager.SIGNATURE_MATCH) {
            throw new SecurityException("firma distinta");
        }
    }

    private final IUnboundTunnel.Stub binder = new IUnboundTunnel.Stub() {
        @Override
        public int getApiVersion() {
            return VERSION;
        }

        @Override
        public long requestModeChangeNonce() {
            enforceCaller();
            synchronized (ControlService.this) {
                long n;
                do {
                    n = random.nextLong();
                } while (n == 0);
                nonce = n;
                nonceExpires = SystemClock.elapsedRealtime() + NONCE_TTL_MS;
                return n;
            }
        }

        @Override
        public int setMode(int mode, long consentNonce) {
            enforceCaller();
            int result = changeMode(mode, consentNonce);
            // Auditoría: cada petición de cambio deja una línea (sin datos de
            // la persona), así se puede comprobar una por confirmación.
            Log.i("UnboundControl", "setMode modo=" + mode + " uid=" + Binder.getCallingUid()
                    + " resultado=" + result);
            return result;
        }

        private int changeMode(int mode, long consentNonce) {
            synchronized (ControlService.this) {
                boolean valid = consentNonce != 0 && consentNonce == nonce
                        && SystemClock.elapsedRealtime() < nonceExpires;
                nonce = 0;
                if (!valid) {
                    return RESULT_DENIED;
                }
            }
            if (mode != MODE_BLOCK && mode != MODE_TOR && mode != MODE_VPN && mode != MODE_LOCAL) {
                return RESULT_INVALID;
            }
            if (VpnService.prepare(ControlService.this) != null) {
                return RESULT_NEEDS_CONSENT;
            }
            boolean configured = mode != MODE_VPN
                    || new TransportStore(ControlService.this).current() != null;
            TunnelService s = TunnelService.instance();
            if (s != null) {
                s.setMode(mode);
            } else {
                // El servicio lee el modo guardado al arrancar.
                new PolicyStore(ControlService.this).setMode(mode);
                TunnelService.start(ControlService.this);
            }
            // Sin configuración VPN el modo se guarda pero se mantiene el
            // bloqueo (§5: si el transporte no está configurado, mantener bloqueo).
            return configured ? RESULT_OK : RESULT_NOT_CONFIGURED;
        }

        @Override
        public TunnelStatus getStatus() {
            enforceCaller();
            TunnelService s = TunnelService.instance();
            return s == null ? stoppedStatus(ControlService.this) : s.status();
        }

        @Override
        public int importConfig(byte[] signedBundle) {
            enforceCaller();
            int result = importBundle(signedBundle);
            // Auditoría como la de setMode: quién, cuántos bytes y el
            // resultado; nunca el contenido.
            Log.i("UnboundControl", "importConfig uid=" + Binder.getCallingUid()
                    + " bytes=" + (signedBundle == null ? -1 : signedBundle.length) + " resultado=" + result);
            return result;
        }

        private int importBundle(byte[] signedBundle) {
            if (signedBundle == null) {
                return RESULT_INVALID;
            }
            TransportStore store = new TransportStore(ControlService.this);
            ConfigBundle.Error err = store.importBundle(signedBundle);
            if (err == null) {
                TunnelService s = TunnelService.instance();
                if (s != null) {
                    s.configChanged();
                }
                return RESULT_OK;
            }
            switch (err) {
                case BAD_SIGNATURE:
                case UNKNOWN_KEY:
                    return RESULT_BAD_SIGNATURE;
                case EXPIRED:
                case NOT_YET_VALID:
                    return RESULT_EXPIRED;
                default:
                    return RESULT_INVALID;
            }
        }

        @Override
        public String getDevicePublicKey() {
            enforceCaller();
            return new TransportStore(ControlService.this).devicePublicKey();
        }

        @Override
        public int getConfiguredModes() {
            enforceCaller();
            int modes = 1 << TunnelController.MODE_TOR;
            if (new TransportStore(ControlService.this).current() != null) {
                modes |= 1 << TunnelController.MODE_VPN;
            }
            return modes;
        }

        @Override
        public void registerListener(IUnboundTunnelListener listener) {
            enforceCaller();
            if (listener != null) {
                StatusListeners.register(listener);
            }
        }

        @Override
        public void unregisterListener(IUnboundTunnelListener listener) {
            enforceCaller();
            if (listener != null) {
                StatusListeners.unregister(listener);
            }
        }
    };

    /** Estado sin {@link TunnelService} en marcha: bloqueado, con la causa. */
    static TunnelStatus stoppedStatus(android.content.Context ctx) {
        TunnelStatus st = new TunnelStatus();
        st.state = TunnelStatus.STATE_BLOCKED;
        st.cause = VpnService.prepare(ctx) == null ? "servicio detenido" : "sin consentimiento VPN";
        return st;
    }
}
