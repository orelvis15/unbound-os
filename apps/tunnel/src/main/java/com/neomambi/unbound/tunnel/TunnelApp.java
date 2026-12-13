package com.neomambi.unbound.tunnel;

import android.app.Application;
import android.app.NotificationChannel;
import android.app.NotificationManager;

public final class TunnelApp extends Application {

    public static final String CHANNEL_STATUS = "status";

    @Override
    public void onCreate() {
        super.onCreate();
        NotificationChannel channel = new NotificationChannel(
                CHANNEL_STATUS, getString(R.string.channel_status), NotificationManager.IMPORTANCE_LOW);
        channel.setDescription(getString(R.string.channel_status_desc));
        channel.setShowBadge(false);
        getSystemService(NotificationManager.class).createNotificationChannel(channel);
    }
}
