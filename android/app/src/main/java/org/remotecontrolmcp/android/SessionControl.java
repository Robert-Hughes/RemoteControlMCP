package org.remotecontrolmcp.android;

import android.Manifest;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.os.Build;
import java.io.File;

/** Shared UI and authorised ADB entry points into the same private service. */
final class SessionControl {
    private SessionControl() {}

    static void start(Context context, boolean withTunnel, boolean adb) {
        boolean debug = (context.getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        context.startForegroundService(new Intent(context, RemoteService.class)
                .setAction(RemoteService.START)
                .putExtra("tunnel", withTunnel)
                .putExtra("debugRiskAccepted", withTunnel && debug)
                .putExtra("shell", true)
                .putExtra("adb", adb));
    }

    static boolean startSaved(Context context) {
        if (RemoteService.running) return true; // Start is idempotent.
        if (Build.VERSION.SDK_INT >= 33
                && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            return false;
        }
        String id = context.getSharedPreferences("tunnel", Context.MODE_PRIVATE).getString("id", "");
        boolean hasKey = new File(context.getFilesDir(), "tunnel.key").isFile();
        if ((!id.isEmpty() || hasKey) && (!id.matches("[A-Za-z0-9_-]{1,128}") || !hasKey)) {
            return false; // Do not start an incompletely configured tunnel.
        }
        start(context, hasKey, true);
        return true;
    }

    static void stop(Context context) {
        context.stopService(new Intent(context, RemoteService.class));
    }
}
