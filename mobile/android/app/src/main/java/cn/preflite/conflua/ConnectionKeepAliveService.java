package cn.preflite.conflua;

import android.app.Notification;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;
import androidx.core.app.NotificationCompat;
import androidx.core.app.ServiceCompat;
import androidx.core.content.ContextCompat;

public final class ConnectionKeepAliveService extends Service {

    static final String ACTION_START = "cn.preflite.conflua.action.KEEP_ALIVE_START";
    static final String ACTION_STOP = "cn.preflite.conflua.action.KEEP_ALIVE_STOP";
    static final String ACTION_STOP_BY_USER = "cn.preflite.conflua.action.KEEP_ALIVE_STOP_BY_USER";
    static final String ACTION_KEEP_ALIVE_STOPPED = "cn.preflite.conflua.action.KEEP_ALIVE_STOPPED";

    private static final String PREFERENCES = "conflua_android";
    private static final int REQUEST_CODE_OPEN_APP = 1001;
    private static final int REQUEST_CODE_STOP_BY_USER = 1002;

    static boolean start(Context context) {
        if (context == null) {
            return false;
        }
        Intent intent = new Intent(context, ConnectionKeepAliveService.class);
        intent.setAction(ACTION_START);
        try {
            ContextCompat.startForegroundService(context, intent);
            return true;
        } catch (SecurityException | IllegalStateException error) {
            return false;
        }
    }

    static void stop(Context context) {
        if (context == null) {
            return;
        }
        try {
            context.stopService(new Intent(context, ConnectionKeepAliveService.class));
        } catch (SecurityException | IllegalStateException ignored) {
            // Service may already be stopped or blocked when app is backgrounded.
        }
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent != null ? intent.getAction() : ACTION_START;
        if (ACTION_STOP_BY_USER.equals(action)) {
            persistKeepAliveDisabled();
            sendBroadcast(new Intent(ACTION_KEEP_ALIVE_STOPPED).setPackage(getPackageName()));
            stopForegroundGracefully();
            stopSelf();
            return START_NOT_STICKY;
        }
        if (ACTION_STOP.equals(action)) {
            stopForegroundGracefully();
            stopSelf();
            return START_NOT_STICKY;
        }

        ServerProfiles profiles = new ServerProfiles(getSharedPreferences(PREFERENCES, MODE_PRIVATE));
        if (!profiles.backgroundKeepAlive()) {
            stopForegroundGracefully();
            stopSelf();
            return START_NOT_STICKY;
        }

        AndroidNotificationHelper.ensureChannels(this);
        Notification notification = buildKeepAliveNotification();
        int fgsType = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q
            ? ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
            : 0;
        try {
            ServiceCompat.startForeground(
                this,
                AndroidNotificationHelper.KEEP_ALIVE_NOTIFICATION_ID,
                notification,
                fgsType
            );
        } catch (SecurityException | IllegalStateException error) {
            stopForegroundGracefully();
            stopSelf();
            return START_NOT_STICKY;
        }
        return START_STICKY;
    }

    @Override
    public void onTimeout(int startId) {
        handleForegroundTimeout();
    }

    @Override
    public void onTimeout(int startId, int fgsType) {
        handleForegroundTimeout();
    }

    @Override
    public void onDestroy() {
        stopForegroundGracefully();
        super.onDestroy();
    }

    private void handleForegroundTimeout() {
        stopForegroundGracefully();
        stopSelf();
    }

    private void persistKeepAliveDisabled() {
        ServerProfiles profiles = new ServerProfiles(getSharedPreferences(PREFERENCES, MODE_PRIVATE));
        profiles.setBackgroundKeepAlive(false);
    }

    private void stopForegroundGracefully() {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE);
    }

    private Notification buildKeepAliveNotification() {
        Intent openIntent = new Intent(this, MainActivity.class);
        openIntent.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        PendingIntent contentIntent = PendingIntent.getActivity(
            this,
            REQUEST_CODE_OPEN_APP,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
        );

        Intent stopActionIntent = new Intent(this, ConnectionKeepAliveService.class);
        stopActionIntent.setAction(ACTION_STOP_BY_USER);
        PendingIntent stopPendingIntent = PendingIntent.getService(
            this,
            REQUEST_CODE_STOP_BY_USER,
            stopActionIntent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
        );

        return new NotificationCompat.Builder(this, AndroidNotificationHelper.CHANNEL_ID_KEEP_ALIVE)
            .setSmallIcon(R.mipmap.ic_launcher_foreground)
            .setContentTitle(getString(R.string.keep_alive_notification_title))
            .setContentText(getString(R.string.keep_alive_notification_body))
            .setOngoing(true)
            .setSilent(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(contentIntent)
            .addAction(0, getString(R.string.keep_alive_notification_stop), stopPendingIntent)
            .build();
    }
}
