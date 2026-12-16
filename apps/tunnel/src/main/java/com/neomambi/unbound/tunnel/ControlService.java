package com.neomambi.unbound.tunnel;

import android.app.Service;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.VpnService;
import android.os.Binder;
import android.os.IBinder;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.SystemClock;
import android.util.Log;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.IUnboundTunnelListener;
import com.neomambi.unbound.common.TunnelStatus;
import com.neomambi.unbound.tunnel.core.BridgeList;
import com.neomambi.unbound.tunnel.core.ConfigBundle;
import com.neomambi.unbound.tunnel.core.Core;
import com.neomambi.unbound.tunnel.core.ServiceRuleSet;

import java.security.SecureRandom;

/**
 * Servicio Binder de control (§4). Además del permiso de firma del manifiesto,
 * cada operación comprueba que el llamante comparte firma con este paquete y
 * pertenece al mismo usuario.
 *
 * <p>Las reglas (quién llama, el permiso de un solo uso, el resultado de cada
 * operación) están en {@link Core#rules()}; aquí solo se lee lo que sabe
 * Android y se aplica lo decidido.
 */
public final class ControlService extends Service {

    private final SecureRandom random = new SecureRandom();
    /** Permiso de cambio de modo: {nonce, caduca} (ServiceRuleSet#gateIssue). */
    private final long[] gate = new long[2];

    @Override
    public IBinder onBind(Intent intent) {
        return binder;
    }

    private void enforceCaller() {
        int uid = Binder.getCallingUid();
        int me = Process.myUid();
        int verdict = Core.rules().callerVerdict(uid, me,
                () -> getPackageManager().checkSignatures(uid, me) == PackageManager.SIGNATURE_MATCH);
        if (verdict == ServiceRuleSet.CALLER_OTHER_USER) {
            throw new SecurityException("otro usuario");
        }
        if (verdict != ServiceRuleSet.CALLER_OK) {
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
                return Core.rules().gateIssue(gate, SystemClock.elapsedRealtime(), random::nextLong);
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
            boolean valid;
            synchronized (ControlService.this) {
                valid = Core.rules().gateConsume(gate, consentNonce, SystemClock.elapsedRealtime());
            }
            return Core.rules().modeChange(valid, mode, modeEnv);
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
                reconnect();
            }
            return Core.rules().importResult(err);
        }

        private void reconnect() {
            TunnelService s = TunnelService.instance();
            if (s != null) {
                s.configChanged();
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
            return Core.rules().configuredModes(new TransportStore(ControlService.this).current() != null);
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

        // Auditoría de los puentes: quién, cuántos y el resultado; nunca
        // cuáles (un puente en un registro deja de servir).

        @Override
        public int[] setTorBridges(String lines) {
            enforceCaller();
            BridgeList list = Core.rules().parseBridges(lines == null ? "" : lines);
            int reason = list.reason;
            if (list.ok()) {
                if (new TransportStore(ControlService.this).setOwnBridges(list.lines)) {
                    reconnect();
                } else {
                    reason = BRIDGE_STORAGE;
                }
            }
            Log.i("UnboundControl", "setTorBridges uid=" + Binder.getCallingUid()
                    + " puentes=" + list.lines.size() + " motivo=" + reason);
            return new int[] {reason, list.line};
        }

        @Override
        public int clearTorBridges() {
            enforceCaller();
            int result = RESULT_DENIED;
            if (new TransportStore(ControlService.this).clearOwnBridges()) {
                reconnect();
                result = RESULT_OK;
            }
            Log.i("UnboundControl", "clearTorBridges uid=" + Binder.getCallingUid() + " resultado=" + result);
            return result;
        }

        @Override
        public String getTorBridges() {
            enforceCaller();
            return String.join("\n", new TransportStore(ControlService.this).ownBridges());
        }

        @Override
        public int[] getTorBridgeState() {
            enforceCaller();
            TransportStore.TorBridges b = new TransportStore(ControlService.this).torBridges();
            return new int[] {b.plan, b.lines.size()};
        }

        // Salida por la malla (docs/SALIDA-MALLA.md): sin direcciones en el registro.

        @Override
        public int relayEgress(ParcelFileDescriptor fd, String ip, int port) {
            enforceCaller();
            if (fd == null) {
                throw new IllegalArgumentException("fd");
            }
            TunnelService s = TunnelService.instance();
            if (s == null) {
                try {
                    fd.close();
                } catch (java.io.IOException ignored) {
                    // ya cerrado
                }
                return EGRESS_NO_TOR;
            }
            int r = s.relayEgress(fd, ip, port);
            Log.i("UnboundControl", "relayEgress uid=" + Binder.getCallingUid() + " resultado=" + r);
            return r;
        }

        @Override
        public void setMeshEgress(boolean enabled) {
            enforceCaller();
            new PolicyStore(ControlService.this).setMeshEgress(enabled);
            TunnelService s = TunnelService.instance();
            if (s != null) {
                s.setMeshEgress(enabled);
            }
            Log.i("UnboundControl", "setMeshEgress " + enabled + " uid=" + Binder.getCallingUid());
        }

        @Override
        public boolean getMeshEgress() {
            enforceCaller();
            return new PolicyStore(ControlService.this).meshEgress();
        }

        @Override
        public void meshEgressChanged() {
            enforceCaller();
            TunnelService s = TunnelService.instance();
            if (s != null) {
                s.refreshMeshLinks();
            }
        }
    };

    /** Lo que consulta y hace el cambio de modo en Android. */
    private final ServiceRuleSet.ModeEnv modeEnv = new ServiceRuleSet.ModeEnv() {
        @Override
        public boolean needsConsent() {
            return VpnService.prepare(ControlService.this) != null;
        }

        @Override
        public boolean vpnConfigured() {
            return new TransportStore(ControlService.this).current() != null;
        }

        @Override
        public void apply(int mode) {
            TunnelService s = TunnelService.instance();
            if (s != null) {
                s.setMode(mode);
            } else {
                // El servicio lee el modo guardado al arrancar.
                new PolicyStore(ControlService.this).setMode(mode);
                TunnelService.start(ControlService.this);
            }
        }
    };

    /** Estado sin {@link TunnelService} en marcha: bloqueado, con la causa. */
    static TunnelStatus stoppedStatus(android.content.Context ctx) {
        TunnelStatus st = new TunnelStatus();
        st.state = TunnelStatus.STATE_BLOCKED;
        st.cause = Core.rules().stoppedCause(VpnService.prepare(ctx) == null);
        return st;
    }
}
