package com.neomambi.unbound.settings.ui;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.IBinder;
import android.os.RemoteException;
import android.text.format.Formatter;
import android.util.Log;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.IUnboundTunnelListener;
import com.neomambi.unbound.common.TunnelStatus;
import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.ui.PlatformSource;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Fuente {@code unbound.tunnel.status}: vincula el servicio de túnel y emite
 * instantáneas con la época de la vinculación (formato en {@link StatusPayload}).
 *
 * <p>Sin lógica de presentación: decidir qué mostrar y descartar eventos
 * atrasados es trabajo de {@code rust/apps/settings}. Aquí solo se garantiza que
 * cada vinculación tiene una época nueva, que toda pérdida se avisa con su
 * época y que las lecturas salen en orden: cada aviso del servicio provoca una
 * lectura nueva de {@code getStatus()} en un único hilo, así la última
 * instantánea emitida es siempre la más reciente.
 */
final class TunnelStatusSource implements PlatformSource {

    static final String NAME = "unbound.tunnel.status";
    private static final String TAG = "UnboundStatus";

    @Override
    public AutoCloseable start(Context ctx, byte[] args, Emitter out) {
        Binding b = new Binding(ctx.getApplicationContext(), out);
        b.open();
        return b::close;
    }

    private static final class Binding implements ServiceConnection {
        private final Context ctx;
        private final Emitter out;
        private final ExecutorService io =
                Executors.newSingleThreadExecutor(r -> new Thread(r, "unbound-status"));
        private final Object lock = new Object();

        // Protegidos por lock.
        private int epoch;
        private boolean closed;
        private IUnboundTunnel service;
        private IBinder binder;
        private Listener listener;
        private IBinder.DeathRecipient death;

        Binding(Context ctx, Emitter out) {
            this.ctx = ctx;
            this.out = out;
        }

        void open() {
            Intent i = new Intent(Unbound.ACTION_BIND_TUNNEL).setPackage(Unbound.PKG_TUNNEL);
            boolean ok;
            try {
                ok = ctx.bindService(i, this, Context.BIND_AUTO_CREATE);
            } catch (SecurityException e) {
                Log.w(TAG, "sin permiso para vincular el túnel", e);
                ok = false;
            }
            if (!ok) {
                Log.i(TAG, "no se pudo vincular el túnel");
                lost(currentEpoch());
            }
        }

        void close() {
            IUnboundTunnel s;
            Listener l;
            IBinder b;
            IBinder.DeathRecipient d;
            synchronized (lock) {
                if (closed) {
                    return;
                }
                closed = true;
                s = service;
                l = listener;
                b = binder;
                d = death;
                service = null;
                listener = null;
                death = null;
            }
            io.execute(() -> detach(s, l, b, d));
            io.shutdown();
            try {
                // Obligatorio aunque bindService devolviera false.
                ctx.unbindService(this);
            } catch (IllegalArgumentException ignored) {
                // nunca se registró
            }
        }

        private int currentEpoch() {
            synchronized (lock) {
                return epoch;
            }
        }

        @Override
        public void onServiceConnected(ComponentName name, IBinder b) {
            int e;
            synchronized (lock) {
                if (closed) {
                    return;
                }
                e = ++epoch;
                binder = b;
            }
            io.execute(() -> attach(e, b));
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            lost(currentEpoch());
        }

        @Override
        public void onBindingDied(ComponentName name) {
            // El sistema no volverá a conectar esta vinculación: se rehace.
            lost(currentEpoch());
            synchronized (lock) {
                if (closed) {
                    return;
                }
            }
            try {
                ctx.unbindService(this);
            } catch (IllegalArgumentException ignored) {
                // ya liberada
            }
            open();
        }

        @Override
        public void onNullBinding(ComponentName name) {
            lost(currentEpoch());
        }

        private void attach(int e, IBinder b) {
            IUnboundTunnel s = IUnboundTunnel.Stub.asInterface(b);
            Listener l = new Listener(e, s);
            IBinder.DeathRecipient d = () -> lost(e);
            try {
                if (s.getApiVersion() < 1) {
                    lost(e);
                    return;
                }
                b.linkToDeath(d, 0);
                s.registerListener(l);
            } catch (RemoteException | SecurityException ex) {
                Log.w(TAG, "vinculación " + e + " fallida", ex);
                lost(e);
                return;
            }
            synchronized (lock) {
                if (closed || e != epoch) {
                    detach(s, l, b, d);
                    return;
                }
                service = s;
                listener = l;
                death = d;
            }
            Log.i(TAG, "vinculación " + e + " conectada");
            read(e, s);
        }

        private void detach(IUnboundTunnel s, Listener l, IBinder b, IBinder.DeathRecipient d) {
            if (s != null && l != null) {
                try {
                    s.unregisterListener(l);
                } catch (RemoteException | RuntimeException ignored) {
                    // servicio caído
                }
            }
            if (b != null && d != null) {
                try {
                    b.unlinkToDeath(d, 0);
                } catch (RuntimeException ignored) {
                    // ya muerto
                }
            }
        }

        /** Lectura fresca en el hilo de la fuente (orden garantizado). */
        private void read(int e, IUnboundTunnel s) {
            synchronized (lock) {
                if (closed || e != epoch) {
                    return;
                }
            }
            try {
                TunnelStatus st = s.getStatus();
                if (st == null) {
                    lost(e);
                    return;
                }
                emit(StatusPayload.status(e, st,
                        Formatter.formatShortFileSize(ctx, st.bytesIn),
                        Formatter.formatShortFileSize(ctx, st.bytesOut)));
            } catch (RemoteException | RuntimeException ex) {
                lost(e);
            }
        }

        private void lost(int e) {
            synchronized (lock) {
                if (closed || e != epoch) {
                    return;
                }
                service = null;
            }
            Log.i(TAG, "vinculación " + e + " perdida");
            emit(StatusPayload.lost(e));
        }

        private void emit(byte[] payload) {
            synchronized (lock) {
                if (closed) {
                    return;
                }
            }
            out.data(payload);
        }

        /** Avisos del servicio: cada uno pide una lectura; se agrupan si se acumulan. */
        private final class Listener extends IUnboundTunnelListener.Stub {
            private final int e;
            private final IUnboundTunnel s;
            private final AtomicBoolean pending = new AtomicBoolean();

            Listener(int e, IUnboundTunnel s) {
                this.e = e;
                this.s = s;
            }

            @Override
            public void onStatus(TunnelStatus ignored) {
                if (pending.compareAndSet(false, true)) {
                    try {
                        io.execute(() -> {
                            pending.set(false);
                            read(e, s);
                        });
                    } catch (java.util.concurrent.RejectedExecutionException closedAlready) {
                        pending.set(false);
                    }
                }
            }
        }
    }
}
