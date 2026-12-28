package org.remotecontrolmcp.android;

import android.app.*;
import android.content.*;
import android.os.Build;
import android.os.PowerManager;
import android.os.IBinder;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.net.LocalSocket;
import android.net.LocalSocketAddress;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.concurrent.atomic.AtomicBoolean;

public final class RemoteService extends Service {
    public static final String START = "start", STOP = "stop";
    static volatile String status = "Disabled", tunnelStatus = "Tunnel disabled", setupCode = "";
    static volatile boolean running = false, shellEnabled = false;
    static volatile String currentOperation = "";
    private java.lang.Process server, tunnel;
    private final AtomicBoolean stopping = new AtomicBoolean();
    private File session;
    private final Handler deadline = new Handler(Looper.getMainLooper());
    private long expires;
    private final Runnable watchdog = new Runnable() {
        public void run() {
            if (!running || stopping.get()) return;
            NotificationManager nm = getSystemService(NotificationManager.class);
            if (SystemClock.elapsedRealtime() >= expires || !nm.areNotificationsEnabled() ||
                nm.getNotificationChannel("session").getImportance() == NotificationManager.IMPORTANCE_NONE) {
                stopSelf(); return;
            }
            deadline.postDelayed(this, 10000);
        }
    };
    private final Object auditLock = new Object(), lifecycle = new Object();

    @Override public IBinder onBind(Intent i) { return null; }

    @Override public int onStartCommand(Intent i, int flags, int id) {
        if (i == null || STOP.equals(i.getAction())) { stopSelf(); return START_NOT_STICKY; }
        if (running) return START_NOT_STICKY;
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            status = "Notification permission required for visible sessions";
            stopSelf();
            return START_NOT_STICKY;
        }
        boolean enableTunnel = i.getBooleanExtra("tunnel", false);
        boolean debugBuild = (getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        if (enableTunnel && debugBuild && !i.getBooleanExtra("debugRiskAccepted", false)) {
            status = "Debug tunnel requires explicit owner acknowledgement";
            stopSelf();
            return START_NOT_STICKY;
        }
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("session", "Remote control session", NotificationManager.IMPORTANCE_LOW));
        // A blocked channel is not a visible owner control. Do not run hidden.
        if (!nm.areNotificationsEnabled() || nm.getNotificationChannel("session").getImportance() == NotificationManager.IMPORTANCE_NONE) {
            status = "Enable session notifications before starting";
            stopSelf();
            return START_NOT_STICKY;
        }
        PendingIntent stop = PendingIntent.getService(this, 1,
                new Intent(this, RemoteService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE);
        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        Notification n = new Notification.Builder(this, "session")
                .setSmallIcon(android.R.drawable.stat_sys_upload)
                .setContentTitle("Remote Control MCP enabled")
                .setContentText("Tap to inspect; Stop disables access.")
                .setContentIntent(open).setOngoing(true)
                .addAction(new Notification.Action.Builder(null, "Stop", stop).build()).build();
        startForeground(1, n);
        running = true;
        currentOperation = "";
        shellEnabled = i.getBooleanExtra("shell",false);
        if (shellEnabled) audit("Owner enabled optional shell commands");
        stopping.set(false);
        status = "Starting local session";
        tunnelStatus = enableTunnel ? "Tunnel requested" : "Tunnel disabled";
        if (enableTunnel && debugBuild) audit("Owner accepted debug tunnel credential extraction risk");
        expires = SystemClock.elapsedRealtime() + 24 * 60 * 60 * 1000L;
        deadline.post(watchdog);
        try {
            session = new File(getFilesDir(), "session");
            if (!session.isDirectory() && !session.mkdir()) throw new IOException("Cannot create private session");
            android.system.Os.chmod(session.getAbsolutePath(), 0700);
            byte[] random = new byte[32]; new SecureRandom().nextBytes(random);
            StringBuilder hex = new StringBuilder(64);
            for (byte b : random) hex.append(String.format(java.util.Locale.ROOT, "%02x", b & 255));
            setupCode = hex.toString();
            File secret = new File(session, "helper-secret");
            try (FileOutputStream out = new FileOutputStream(secret, false)) {
                out.write(setupCode.getBytes(StandardCharsets.US_ASCII));
            }
            android.system.Os.chmod(secret.getAbsolutePath(), 0600);
            File binary = new File(getApplicationInfo().nativeLibraryDir, "libandroid_server.so");
            java.util.ArrayList<String> command = new java.util.ArrayList<>(java.util.Arrays.asList(binary.getAbsolutePath(),session.getAbsolutePath()));
            if (shellEnabled) command.add("--allow-shell");
            server = new ProcessBuilder(command)
                    .redirectErrorStream(true).start();
            java.lang.Process active = server;
            new Thread(() -> watchServer(active, enableTunnel), "MCP monitor").start();
        } catch (Exception e) {
            status = "Start failed: " + e.getClass().getSimpleName();
            audit(status);
            stopSelf();
        }
        return START_NOT_STICKY;
    }

    private void watchServer(java.lang.Process p, boolean enableTunnel) {
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = reader.readLine()) != null) {
                if (stopping.get()) break;
                if (line.startsWith("Android device info request ")) {
                    publishDeviceInfo(line.substring("Android device info request ".length()));
                    continue;
                }
                audit(line);
                if (line.startsWith("android request: ")) currentOperation=line.substring("android request: ".length());
                else if (line.startsWith("android request result: ")) currentOperation="";
                if (line.equals("Android MCP private socket listening")) {
                    status = "Waiting for ADB helper";
                    if (enableTunnel) startTunnel();
                } else if (line.equals("Android shell helper authenticated")) {
                    status = "Shell helper connected";
                    setupCode = "";
                    new File(session, "helper-secret").delete();
                } else if (line.equals("Android shell helper disconnected")) {
                    status = "Shell helper disconnected; stop and restart to reattach";
                }
            }
        } catch (IOException ignored) { }
        if (!stopping.get()) {
            status = "MCP server stopped";
            stopSelf();
        }
    }

    // Query normal app APIs on demand, not a stale background snapshot, and never read
    // network identifiers, addresses, account details, or private app contents.
    private void publishDeviceInfo(String request) {
        if (!request.matches("[0-9]{1,20}") || stopping.get()) return;
        File tmp = new File(session, "device-info.tmp");
        File destination = new File(session, "device-info");
        try {
            android.net.ConnectivityManager cm = getSystemService(android.net.ConnectivityManager.class);
            android.net.Network active = cm.getActiveNetwork();
            android.net.NetworkCapabilities capabilities = active == null ? null : cm.getNetworkCapabilities(active);
            String transport = "none or unavailable";
            if (capabilities != null) {
                java.util.ArrayList<String> names = new java.util.ArrayList<>();
                if (capabilities.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI)) names.add("Wi-Fi");
                if (capabilities.hasTransport(android.net.NetworkCapabilities.TRANSPORT_CELLULAR)) names.add("cellular");
                if (capabilities.hasTransport(android.net.NetworkCapabilities.TRANSPORT_ETHERNET)) names.add("Ethernet");
                if (capabilities.hasTransport(android.net.NetworkCapabilities.TRANSPORT_VPN)) names.add("VPN");
                transport = names.isEmpty() ? "other" : android.text.TextUtils.join(", ", names);
            }
            PowerManager power = getSystemService(PowerManager.class);
            KeyguardManager keyguard = getSystemService(KeyguardManager.class);
            String state = request + "\nAndroid " + Build.VERSION.RELEASE
                    + "\nActive network transport: " + transport
                    + "\nInteractive: " + power.isInteractive()
                    + "\nDevice locked: " + keyguard.isDeviceLocked()
                    + "\nKeyguard locked: " + keyguard.isKeyguardLocked() + "\n";
            try (FileOutputStream out = new FileOutputStream(tmp,false)) {
                android.system.Os.chmod(tmp.getAbsolutePath(),0600);
                out.write(state.getBytes(StandardCharsets.UTF_8));
            }
            android.system.Os.rename(tmp.getAbsolutePath(),destination.getAbsolutePath());
        } catch (Exception ignored) {
            // Return unavailable rather than cached or fabricated status.
            tmp.delete();
        }
    }
    private void audit(String line) {
        // The native server emits only fixed operation/status names; the tunnel's raw logs
        // are deliberately never retained (they can contain credentials or request details).
        synchronized (auditLock) {
            File log = new File(getFilesDir(), "audit.log");
            if (log.length() > 1024 * 1024L) {
                File old = new File(getFilesDir(), "audit.old");
                old.delete(); log.renameTo(old);
            }
            try (FileWriter writer = new FileWriter(log, true)) {
                writer.write(System.currentTimeMillis() + " " + line + "\n");
            } catch (IOException ignored) { }
        }
    }

    private void startTunnel() {
        synchronized (lifecycle) {
            if (stopping.get()) return;
            String id = getSharedPreferences("tunnel", MODE_PRIVATE).getString("id", "");
            File binary = new File(getApplicationInfo().nativeLibraryDir, "libtunnel_client.so");
            File key = new File(getFilesDir(), "tunnel.key");
            if (!id.matches("[A-Za-z0-9_-]{1,128}") || !key.isFile() || key.length() == 0 || !binary.isFile()) {
                tunnelStatus = "Tunnel not configured or runtime missing";
                audit(tunnelStatus);
                return;
            }
            try {
                File health = new File(session, "health.sock");
                health.delete();
                File launcher = new File(getApplicationInfo().nativeLibraryDir, "libandroid_server.so");
                // The same UID-owned native launcher installs a parent-death signal then execs
                // the official runtime. The privileged helper never receives the key or tunnel ID.
                ProcessBuilder pb = new ProcessBuilder(launcher.getAbsolutePath(), "--exec-tunnel", binary.getAbsolutePath(),
                        "run", "--control-plane.tunnel-id=" + id, "--control-plane.api-key=file:" + key.getAbsolutePath(),
                        "--mcp.server-url=channel=main,url=http://localhost/mcp,unix-socket=" + new File(session,"mcp.sock").getAbsolutePath(),
                        "--health.unix-socket=" + health.getAbsolutePath(),
                        "--control-plane.poll-channel=main",
                        "--harpoon.hosts-include-loopback=false", "--harpoon.hosts-include-private=false",
                        "--mcp.oauth-discovery=disabled", "--log.http-raw-unsafe=false", "--log.format=json");
                pb.environment().put("HOME", getFilesDir().getAbsolutePath());
                pb.environment().put("XDG_CONFIG_HOME", getFilesDir().getAbsolutePath());
                pb.environment().put("TMPDIR", getCacheDir().getAbsolutePath());
                pb.environment().put("GODEBUG", "netdns=cgo");
                tunnel = pb.redirectErrorStream(true).start();
                tunnelStatus = "Tunnel runtime starting";
                audit(tunnelStatus);
                java.lang.Process active = tunnel;
                new Thread(() -> watchTunnel(active), "Tunnel monitor").start();
                new Thread(() -> watchReadiness(active, health), "Tunnel readiness").start();
            } catch (Exception e) {
                tunnelStatus = "Tunnel could not start: " + e.getClass().getSimpleName();
                audit(tunnelStatus);
            }
        }
    }

    private void watchTunnel(java.lang.Process active) {
        // Drain output to prevent child blocked on a pipe; never write raw logs to storage or logcat.
        try (InputStream in = active.getInputStream()) {
            byte[] buffer = new byte[4096];
            while (in.read(buffer) != -1) { /* discard raw output */ }
            int code = active.waitFor();
            if (!stopping.get()) {
                tunnelStatus = "Tunnel stopped (exit " + code + ")";
                audit(tunnelStatus);
            }
        } catch (IOException | InterruptedException ignored) { }
    }

    // Keep health parsing private and bounded. Never log response bodies or runtime IDs.
    private static String healthResponse(File health, String path) throws IOException {
        try (LocalSocket socket = new LocalSocket()) {
            socket.connect(new LocalSocketAddress(health.getAbsolutePath(), LocalSocketAddress.Namespace.FILESYSTEM));
            socket.setSoTimeout(1500);
            socket.getOutputStream().write(("GET " + path + " HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
            socket.getOutputStream().flush();
            InputStream in = socket.getInputStream();
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] buffer = new byte[2048];
            int count;
            while ((count = in.read(buffer)) != -1) {
                if (bytes.size() + count > 16384) throw new IOException("Health response too large");
                bytes.write(buffer,0,count);
            }
            return bytes.toString(StandardCharsets.UTF_8.name());
        }
    }

    private static boolean readyResponse(String response) {
        int lineEnd = response.indexOf("\r\n");
        return lineEnd > 0 && response.substring(0,lineEnd).matches("HTTP/1\\.[01] 200(?: .*)?");
    }

    private static String controlPlaneStatus(String response) {
        int body = response.indexOf("\r\n\r\n");
        if (!readyResponse(response) || body < 0) return "control-plane awaiting successful poll";
        try {
            // The upstream component response is bounded JSON. Its small response is
            // ordinarily Content-Length encoded; parse the JSON object if chunk-framed.
            String payload = response.substring(body + 4);
            int first = payload.indexOf('{'), last = payload.lastIndexOf('}');
            if (first < 0 || last < first) return "control-plane awaiting successful poll";
            org.json.JSONObject json = new org.json.JSONObject(payload.substring(first,last+1));
            org.json.JSONObject details = json.optJSONObject("details");
            if (json.optInt("schema_version") == 1 && "ok".equals(json.optString("status")) &&
                !"stopped".equals(json.optString("state")) && details != null &&
                details.optLong("consecutive_failures",-1) == 0 && !details.isNull("last_success") &&
                !details.optString("last_success","").isEmpty()) {
                double age=details.optDouble("current_poll_age_seconds",0);
                double allowed=details.optDouble("deadline_seconds",0);
                if (!"polling".equals(json.optString("state")) || allowed <= 0 || age <= allowed + 5)
                    return "control-plane poll verified";
            }
            if (details != null && details.optLong("consecutive_failures",0) > 0)
                return "control-plane retrying";
        } catch (org.json.JSONException ignored) { }
        return "control-plane awaiting successful poll";
    }

    private void watchReadiness(java.lang.Process active, File health) {
        String last = "";
        while (!stopping.get() && active.isAlive()) {
            boolean ready = false;
            String polling = "control-plane awaiting successful poll";
            try {
                ready = readyResponse(healthResponse(health,"/readyz"));
                polling = controlPlaneStatus(healthResponse(health,"/health/control-plane"));
            } catch (IOException ignored) { }
            if (stopping.get() || !active.isAlive()) break;
            String current = (ready ? "Tunnel runtime ready" : "Tunnel runtime not ready") + "; " + polling;
            if (!current.equals(last)) {
                tunnelStatus = current;
                audit(current);
                last = current;
            }
            try { Thread.sleep(5000); } catch (InterruptedException e) { break; }
        }
    }
    @Override public void onDestroy() {
        deadline.removeCallbacksAndMessages(null);
        stopping.set(true);
        synchronized (lifecycle) {
            if (tunnel != null) tunnel.destroyForcibly();
            if (server != null) server.destroyForcibly();
        }
        running = false;
        currentOperation = "";
        shellEnabled = false;
        setupCode = "";
        if (session != null) {
            new File(session, "helper-secret").delete();
            new File(session, "mcp.sock").delete();
            new File(session, "health.sock").delete();
            new File(session, "device-info").delete();
            new File(session, "device-info.tmp").delete();
        }
        audit("Session stopped");
        status = "Disabled";
        tunnelStatus = "Tunnel disabled";
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
}
