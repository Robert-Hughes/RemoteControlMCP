package org.remotecontrolmcp.android;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.util.Log;

/** Explicit commands from an authorised ADB host. The manifest requires DUMP. */
public final class SessionReceiver extends BroadcastReceiver {
    public static final String START = "org.remotecontrolmcp.android.START_SESSION";
    public static final String STOP = "org.remotecontrolmcp.android.STOP_SESSION";

    @Override public void onReceive(Context context, Intent intent) {
        boolean accepted = false;
        try {
            if (START.equals(intent.getAction())) {
                accepted = SessionControl.startSaved(context);
            } else if (STOP.equals(intent.getAction())) {
                SessionControl.stop(context);
                accepted = true; // Stop is idempotent.
            }
        } catch (RuntimeException e) {
            Log.w("RemoteControlMCP", "ADB session control failed: " + e.getClass().getSimpleName());
        }
        if (isOrderedBroadcast()) {
            setResultCode(accepted ? Activity.RESULT_OK : Activity.RESULT_CANCELED);
        }
        Log.i("RemoteControlMCP", "ADB session command " + (accepted ? "accepted" : "refused"));
    }
}
