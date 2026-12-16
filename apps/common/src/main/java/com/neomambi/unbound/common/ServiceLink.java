package com.neomambi.unbound.common;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.IBinder;
import android.os.IInterface;
import android.os.Looper;
import android.os.SystemClock;

/**
 * Enlace perezoso con un servicio de otra app de Unbound OS, para hilos que
 * pueden esperar (nunca el principal: la conexión llega por él). Se enlaza en la
 * primera llamada a {@link #get} y se mantiene hasta {@link #close}; si el otro
 * proceso muere, se vuelve a enlazar en la siguiente.
 */
public final class ServiceLink<T extends IInterface> {

    /** {@code IFoo.Stub::asInterface}. */
    public interface Cast<T> {
        T of(IBinder binder);
    }

    private final Context context;
    private final Intent intent;
    private final Cast<T> cast;
    private final Object lock = new Object();
    private T service;
    private boolean bound;

    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            synchronized (lock) {
                service = cast.of(binder);
                lock.notifyAll();
            }
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            synchronized (lock) {
                service = null;
            }
        }

        @Override
        public void onBindingDied(ComponentName name) {
            synchronized (lock) {
                service = null;
                unbind();
            }
        }
    };

    public ServiceLink(Context context, String action, String pkg, Cast<T> cast) {
        this.context = context.getApplicationContext() != null ? context.getApplicationContext() : context;
        this.intent = new Intent(action).setPackage(pkg);
        this.cast = cast;
    }

    /** El servicio, o null si no se pudo enlazar en {@code timeoutMillis}. */
    public T get(long timeoutMillis) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            throw new IllegalStateException("ServiceLink.get en el hilo principal");
        }
        synchronized (lock) {
            if (!bound) {
                try {
                    bound = context.bindService(intent, connection, Context.BIND_AUTO_CREATE);
                } catch (SecurityException e) {
                    bound = false;
                }
                if (!bound) {
                    return null;
                }
            }
            long end = SystemClock.elapsedRealtime() + timeoutMillis;
            while (service == null) {
                long left = end - SystemClock.elapsedRealtime();
                if (left <= 0) {
                    return null;
                }
                try {
                    lock.wait(left);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    return null;
                }
            }
            return service;
        }
    }

    public void close() {
        synchronized (lock) {
            service = null;
            unbind();
        }
    }

    private void unbind() {
        if (bound) {
            bound = false;
            try {
                context.unbindService(connection);
            } catch (IllegalArgumentException ignored) {
                // ya desenlazado
            }
        }
    }
}
