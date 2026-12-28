package org.remotecontrolmcp.android;

import android.app.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.graphics.Insets;
import android.os.*;
import android.view.*;
import android.widget.*;
import java.io.*;

public final class MainActivity extends Activity {
    private static final int PICK_KEY = 100;
    // Discover the extracted executable using the installed package path, not this PC's checkout.
    // PowerShell / POSIX single quotes protect the remote shell expression; the temporary token
    // flows directly through an on-device pipe, never via CLI arguments or host storage.
    private static final String HELPER_DISCOVERY = "p=$(pm path org.remotecontrolmcp.android | head -n 1); d=${p#package:}; ";
    private static final String BOOTSTRAP_COMMAND = "adb shell '"
            + HELPER_DISCOVERY
            + "run-as org.remotecontrolmcp.android cat files/session/helper-secret | \"${d%/*}/lib/arm64/libandroid_helper.so\" --detach --allow-shell'";
    private static final String RELEASE_BOOTSTRAP_COMMAND = "adb shell -t '"
            + HELPER_DISCOVERY
            + "stty -echo; \"${d%/*}/lib/arm64/libandroid_helper.so\" --detach --allow-shell; stty echo'";
    private final Handler handler = new Handler(Looper.getMainLooper());
    private TextView status, tunnelConnection, sessionStatus, secret, keyStatus, runningOperation, historyPreview;
    private LinearLayout overview, current, history, settingsPage;
    private Button settingsButton;
    private boolean settingsVisible;
    private long lastAuditModified=-1, lastAuditSize=-1;

    private Button start, importKey, enterKey, forgetKey, diagnostic;
    private EditText tunnelId;
    private boolean codeVisible, diagnosticRunning;
    private boolean debugBuild;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        debugBuild = (getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(0xfff2f5f9);
        LinearLayout layout = column();
        int pad = dp(16);
        layout.setPadding(pad, pad, pad, pad);
        layout.setOnApplyWindowInsetsListener((v, insets) -> {
            if (Build.VERSION.SDK_INT >= 30) {
                Insets system = insets.getInsets(WindowInsets.Type.systemBars());
                v.setPadding(pad + system.left, pad + system.top, pad + system.right, pad + system.bottom);
            }
            return insets;
        });
        LinearLayout header = new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);
        ImageView icon = new ImageView(this);
        icon.setImageResource(R.drawable.remote_control_icon);
        icon.setContentDescription(null);
        header.addView(icon,new LinearLayout.LayoutParams(dp(48),dp(48)));
        LinearLayout title = column();
        title.setPadding(dp(12),0,0,0);
        title.addView(label("Remote Control MCP",23,0xff242933,true));
        title.addView(label("ANDROID",12,0xff536175,true));
        header.addView(title,new LinearLayout.LayoutParams(0,-2,1));
        settingsButton = action("Settings");
        header.addView(settingsButton);
        settingsButton.setOnClickListener(v -> showSettings(!settingsVisible));
        layout.addView(header);
        overview = card(layout,"Session status");
        sessionStatus = label("Disabled",20,0xff536175,true);
        overview.addView(sessionStatus);
        status = label("",15,0xff242933,false);
        status.setPadding(0,dp(8),0,dp(6));
        overview.addView(status);
        tunnelConnection = label("",15,0xff242933,false);
        overview.addView(tunnelConnection);
        overview.addView(label("Local app · separate ADB shell helper · no root",12,0xff536175,false));
        LinearLayout actions = new LinearLayout(this);
        actions.setPadding(0,dp(8),0,0);
        start = action("Start session");
        actions.addView(start,new LinearLayout.LayoutParams(0,-2,1));
        overview.addView(actions);
        secret = label("",14,0xff242933,false);
        secret.setTextIsSelectable(true);
        overview.addView(secret);

        settingsPage = column();
        settingsPage.setVisibility(View.GONE);
        layout.addView(settingsPage);
        LinearLayout connection = card(settingsPage,"OpenAI tunnel");
        connection.addView(label("The configured tunnel starts with the session. Use a separate Android key.",14,0xff536175,false));
        tunnelId = new EditText(this);
        tunnelId.setSingleLine();
        tunnelId.setTextColor(0xff242933);
        tunnelId.setHintTextColor(0xff536175);
        tunnelId.setHint("Android tunnel ID");
        tunnelId.setText(getSharedPreferences("tunnel", MODE_PRIVATE).getString("id", ""));
        connection.addView(tunnelId);
        keyStatus = label("",14,0xff536175,false);
        keyStatus.setPadding(0,dp(8),0,0);
        connection.addView(keyStatus);
        enterKey = action("Enter key");
        connection.addView(enterKey);
        enterKey.setOnClickListener(v -> enterKeyDirectly());
        importKey = action("Import key file");
        connection.addView(importKey);
        forgetKey = action("Forget key");
        connection.addView(forgetKey);
        current = card(layout,"Currently running");
        runningOperation = label("No active requests",15,0xff536175,false);
        current.addView(runningOperation);
        history = card(layout,"History");
        historyPreview = label("No recorded operations",14,0xff242933,false);
        history.addView(historyPreview);
        Button audit = action("View recent audit");
        history.addView(audit);
        audit.setOnClickListener(v -> showAudit());

        LinearLayout advanced = card(settingsPage,"Advanced");
        if (debugBuild) {
            diagnostic = action("Native runtime diagnostics");
            advanced.addView(diagnostic);
            diagnostic.setOnClickListener(v -> runNativeDiagnostics(diagnostic));
            advanced.addView(label("Development build: authorised ADB hosts can extract the stored key. Use a dedicated revocable key.",14,0xff984511,true));
        }
        advanced.addView(label("Start enables the configured connection and ADB shell capabilities (UID 2000, not root). Sessions expire after 24 hours. Stop disconnects the session.",14,0xff536175,false));
        scroll.addView(layout);
        setContentView(scroll);

        importKey.setOnClickListener(v -> {
            if (debugBuild) {
                new AlertDialog.Builder(this).setTitle("Import a dedicated development tunnel key?")
                        .setMessage("An authorised ADB host can read this app's private key file. Import only a separate, revocable Android-specific key; never reuse the desktop tunnel key.")
                        .setPositiveButton("Choose key file", (d,w) -> pickKey())
                        .setNegativeButton("Cancel",null).show();
            } else pickKey();
        });
        forgetKey.setOnClickListener(v -> new AlertDialog.Builder(this)
                .setTitle("Forget this phone's tunnel key?")
                .setMessage("This removes its local copy only. Revoke the corresponding key in OpenAI's tunnel portal if necessary.")
                .setPositiveButton("Forget", (d,w) -> { new File(getFilesDir(),"tunnel.key").delete(); })
                .setNegativeButton("Cancel", null).show());

        start.setOnClickListener(v -> {
            if (RemoteService.running) {
                stopService(new Intent(this, RemoteService.class));
                return;
            }
            if (Build.VERSION.SDK_INT >= 33 &&
                    checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS}, 11);
                return;
            }
            String id = tunnelId.getText().toString().trim();
            boolean hasKey = new File(getFilesDir(),"tunnel.key").isFile();
            if ((!id.isEmpty() || hasKey) && (!id.matches("[A-Za-z0-9_-]{1,128}") || !hasKey)) {
                Toast.makeText(this,"Finish configuring the Android tunnel ID and credential first",Toast.LENGTH_LONG).show();
                return;
            }
            getSharedPreferences("tunnel", MODE_PRIVATE).edit().putString("id", id).apply();
            launchSession(hasKey);
        });
        handler.post(new Runnable() {
            public void run() {
                setTextIfChanged(sessionStatus, RemoteService.running ? (RemoteService.shellEnabled ? "Session enabled · shell access" : "Session enabled") : "Disabled");

                sessionStatus.setTextColor(RemoteService.running ? 0xff197044 : 0xff536175);
                setTextIfChanged(status, RemoteService.running ? RemoteService.status : "Shell helper · Not connected");
                setTextIfChanged(runningOperation, RemoteService.currentOperation.isEmpty() ? "No active requests" : RemoteService.currentOperation);
                updateHistory();
                boolean connected = RemoteService.tunnelStatus.equals("Tunnel runtime ready; control-plane poll verified");
                setTextIfChanged(tunnelConnection, connected ? "OpenAI tunnel · Connected (poll verified)" : RemoteService.tunnelStatus);
                tunnelConnection.setTextColor(connected ? 0xff197044 : 0xff536175);
                String code = RemoteService.setupCode;
                setTextIfChanged(secret, code.isEmpty() ? "" : (debugBuild
                        ? "Run this on a PC with authorised ADB access:\n" + BOOTSTRAP_COMMAND
                        : "Run this on a PC with authorised ADB access and enter the one-time setup code when prompted:\n" + RELEASE_BOOTSTRAP_COMMAND + "\nCode:\n" + code));
                secret.setVisibility(code.isEmpty() ? View.GONE : View.VISIBLE);
                // Avoid copying even the ephemeral setup token into screenshots or recents.
                if (codeVisible != (!debugBuild && !code.isEmpty())) {
                    codeVisible = !debugBuild && !code.isEmpty();
                    if (!codeVisible) getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
                    else getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
                }
                boolean hasKey = new File(getFilesDir(),"tunnel.key").isFile();
                setTextIfChanged(keyStatus, hasKey ? "Credential stored on this device" : "No Android tunnel credential stored");
                setTextIfChanged(start, RemoteService.running ? "Stop session" : "Start session");
                if (diagnostic != null) diagnostic.setEnabled(!RemoteService.running && !diagnosticRunning);

                tunnelId.setEnabled(!RemoteService.running);
                enterKey.setEnabled(!RemoteService.running && !hasKey);
                importKey.setEnabled(!RemoteService.running && !hasKey);
                forgetKey.setEnabled(!RemoteService.running && hasKey);
                handler.postDelayed(this, 500);
            }
        });
    }

    private void showSettings(boolean show) {
        if (!show && !RemoteService.running) {
            String id=tunnelId.getText().toString().trim();
            if (!id.isEmpty() && !id.matches("[A-Za-z0-9_-]{1,128}")) {
                tunnelId.setError("Invalid tunnel ID");
                return;
            }
            getSharedPreferences("tunnel",MODE_PRIVATE).edit().putString("id",id).apply();
        }
        settingsVisible=show;
        settingsPage.setVisibility(show ? View.VISIBLE : View.GONE);
        overview.setVisibility(show ? View.GONE : View.VISIBLE);
        current.setVisibility(show ? View.GONE : View.VISIBLE);
        history.setVisibility(show ? View.GONE : View.VISIBLE);
        settingsButton.setText(show ? "Done" : "Settings");
    }

    @Override public void onBackPressed() {
        if (settingsVisible) showSettings(false);
        else super.onBackPressed();
    }

    private void updateHistory() {
        if (settingsVisible) return;
        File audit = new File(getFilesDir(),"audit.log");
        long size=audit.length(), modified=audit.lastModified();
        if (size==lastAuditSize && modified==lastAuditModified) return;
        lastAuditSize=size; lastAuditModified=modified;
        try (RandomAccessFile file=new RandomAccessFile(audit,"r")) {
            long start=Math.max(0,size-8192);
            file.seek(start);
            byte[] bytes=new byte[(int)(size-start)];
            file.readFully(bytes);
            setTextIfChanged(historyPreview,AuditPresentation.formatSummary(new String(bytes,java.nio.charset.StandardCharsets.UTF_8),start>0));
        } catch (IOException ignored) {
            setTextIfChanged(historyPreview,"No recorded operations");
        }
    }
    private int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }
    private LinearLayout column() {
        LinearLayout view = new LinearLayout(this);
        view.setOrientation(LinearLayout.VERTICAL);
        return view;
    }
    private TextView label(String text, int sp, int color, boolean bold) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(sp);
        view.setTextColor(color);
        if (bold) view.setTypeface(android.graphics.Typeface.DEFAULT, android.graphics.Typeface.BOLD);
        return view;
    }
    private LinearLayout card(LinearLayout parent, String title) {
        LinearLayout card = column();
        android.graphics.drawable.GradientDrawable background = new android.graphics.drawable.GradientDrawable();
        background.setColor(0xffffffff);
        background.setStroke(dp(1), 0xffdce3ed);
        background.setCornerRadius(dp(14));
        card.setBackground(background);
        card.setPadding(dp(16),dp(16),dp(16),dp(16));
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(-1,-2);
        params.topMargin=dp(12);
        parent.addView(card,params);
        TextView heading=label(title,16,0xff075db5,true);
        heading.setPadding(0,0,0,dp(8));
        card.addView(heading);
        return card;
    }
    private Button action(String text) {
        Button button = new Button(this);
        button.setText(text);
        button.setAllCaps(false);
        button.setMinHeight(dp(48));
        return button;
    }
    // A credential-free probe can
    // validate the runtime from the real app process/SELinux domain.
    private void runNativeDiagnostics(Button button) {
        if (!debugBuild || RemoteService.running) return;
        diagnosticRunning = true;
        button.setEnabled(false);
        new Thread(() -> {
            String result;
            try {
                File dir=new File(getApplicationInfo().nativeLibraryDir);
                File launcher=new File(dir,"libandroid_server.so");
                File runtime=new File(dir,"libtunnel_client.so");
                File probe=new File(dir,"libtunnel_dns_probe.so");
                String version=diagnosticCommand(new String[] {launcher.getAbsolutePath(),"--exec-tunnel",runtime.getAbsolutePath(),"--version"});
                String network=probe.isFile() ? diagnosticCommand(new String[] {probe.getAbsolutePath()}) : "No debug-only network probe packaged";
                result=version+"\n"+network;
            } catch(Exception e) { result="Native diagnostic failed: "+e.getClass().getSimpleName(); }
            try (FileWriter writer=new FileWriter(new File(getFilesDir(),"diagnostics.txt"),false)) { writer.write(result); }
            catch(IOException ignored) { }
            final String message=result;
            runOnUiThread(() -> {
                diagnosticRunning = false;
                button.setEnabled(!RemoteService.running);
                if (!isFinishing()) new AlertDialog.Builder(this).setTitle("Native runtime diagnostics")
                        .setMessage(message).setPositiveButton("Close",null).show();
            });
        },"Android native diagnostic").start();
    }

    private String diagnosticCommand(String[] command) throws Exception {
        ProcessBuilder builder=new ProcessBuilder(command).redirectErrorStream(true);
        builder.environment().put("GODEBUG","netdns=cgo+1");
        builder.environment().put("HOME",getFilesDir().getAbsolutePath());
        java.lang.Process child=builder.start();
        ByteArrayOutputStream out=new ByteArrayOutputStream();
        Thread reader=new Thread(() -> {
            try(InputStream in=child.getInputStream()) {
                byte[] buffer=new byte[1024]; int n;
                while((n=in.read(buffer))!=-1) {
                    if(out.size()+n>4096) { child.destroyForcibly(); break; }
                    out.write(buffer,0,n);
                }
            } catch(IOException ignored) { }
        });
        reader.start();
        if(!child.waitFor(20,java.util.concurrent.TimeUnit.SECONDS)) {
            child.destroyForcibly();
            reader.join(1000);
            throw new IOException("Diagnostic timed out");
        }
        reader.join(1000);
        if(reader.isAlive() || child.exitValue()!=0) throw new IOException("Diagnostic process failed");
        return out.toString(java.nio.charset.StandardCharsets.UTF_8.name()).trim();
    }
    private static void setTextIfChanged(TextView view, String value) {
        if (!value.contentEquals(view.getText())) view.setText(value);
    }
    /** Direct owner input into final app-private credential storage. No staging file. */
    private void enterKeyDirectly() {
        File destination = new File(getFilesDir(),"tunnel.key");
        if (RemoteService.running || destination.exists()) return;
        EditText input = new EditText(this);
        input.setHint("Paste Android-only runtime key");
        input.setSingleLine(true);
        input.setInputType(android.text.InputType.TYPE_CLASS_TEXT | android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD);
        input.setImeOptions(android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                | android.view.inputmethod.EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        input.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        input.setSaveEnabled(false);
        input.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(65536)});
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        int pad = (int)(20 * getResources().getDisplayMetrics().density);
        content.setPadding(pad,0,pad,0);
        TextView notice = new TextView(this);
        notice.setText(debugBuild
                ? "Use only this phone's separately created revocable key. Authorised ADB hosts can extract it from this debug build. The key is masked and saved directly in private app storage."
                : "Use only this phone's separately created key. It is masked and saved directly in private app storage.");
        content.addView(notice);
        content.addView(input);
        AlertDialog dialog = new AlertDialog.Builder(this)
                .setTitle("Enter Android tunnel key")
                .setView(content)
                .setPositiveButton("Save key",null)
                .setNegativeButton("Cancel",null)
                .create();
        dialog.setOnShowListener(d -> {
            dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
            dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
            input.requestFocus();
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> {
                if (RemoteService.running || destination.exists()) {
                    input.setError("Stop the session and forget the existing key first");
                    return;
                }
                String key = input.getText().toString().trim();
                if (key.isEmpty() || key.chars().anyMatch(Character::isWhitespace)) {
                    input.setError("Enter a nonempty runtime key without whitespace");
                    return;
                }
                byte[] bytes = key.getBytes(java.nio.charset.StandardCharsets.UTF_8);
                boolean created = false;
                try {
                    // createNewFile is exclusive; existing credential is never overwritten.
                    created = destination.createNewFile();
                    if (!created) throw new IOException("Credential exists");
                    android.system.Os.chmod(destination.getAbsolutePath(),0600);
                    try (FileOutputStream file = new FileOutputStream(destination,false)) { file.write(bytes); }
                    input.getText().clear();
                    dialog.dismiss();
                } catch(Exception ignored) {
                    if(created) destination.delete();
                    input.setError("Could not save key");
                } finally {
                    java.util.Arrays.fill(bytes,(byte)0);
                }
            });
        });
        dialog.setOnDismissListener(d -> input.getText().clear());
        dialog.show();
    }
    private void pickKey() {
        Intent picker = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        picker.setType("*/*");
        picker.addCategory(Intent.CATEGORY_OPENABLE);
        startActivityForResult(picker, PICK_KEY);
    }
    private void launchSession(boolean withTunnel) {
        // Start is the single explicit owner action for the entire configured session.
        startForegroundService(new Intent(this, RemoteService.class).setAction(RemoteService.START)
                .putExtra("tunnel", withTunnel).putExtra("debugRiskAccepted", withTunnel && debugBuild)
                .putExtra("shell",true));
    }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request,result,data);
        if (request != PICK_KEY || result != RESULT_OK || data == null || data.getData() == null || RemoteService.running) return;
        try (InputStream in = getContentResolver().openInputStream(data.getData())) {
            if (in == null) throw new IOException("No file stream");
            ByteArrayOutputStream buffer = new ByteArrayOutputStream();
            byte[] chunk = new byte[4096];
            int read;
            while ((read = in.read(chunk)) != -1) {
                if (buffer.size() + read > 65536) throw new IOException("Key file too large");
                buffer.write(chunk,0,read);
            }
            byte[] bytes = buffer.toByteArray();
            if (bytes.length == 0 || bytes.length > 65536) throw new IOException("Invalid key file size");
            File dst = new File(getFilesDir(),"tunnel.key");
            File tmp = new File(getFilesDir(),"tunnel.key.importing");
            try (FileOutputStream out = new FileOutputStream(tmp)) { out.write(bytes); }
            android.system.Os.chmod(tmp.getAbsolutePath(), 0600);
            if (!tmp.renameTo(dst)) throw new IOException("Cannot save key file");
            java.util.Arrays.fill(bytes, (byte)0);
        } catch (Exception e) {
            new File(getFilesDir(),"tunnel.key.importing").delete();
            Toast.makeText(this,"Could not import key",Toast.LENGTH_LONG).show();
        }
    }
    private void showAudit() {
        String text = "No recorded operations";
        try (RandomAccessFile file = new RandomAccessFile(new File(getFilesDir(),"audit.log"),"r")) {
            long length = file.length(), start = Math.max(0,length - 8192);
            file.seek(start);
            byte[] data = new byte[(int)(length-start)]; file.readFully(data);
            text = AuditPresentation.formatRecent(new String(data,java.nio.charset.StandardCharsets.UTF_8), start > 0);
        } catch(IOException ignored) { }
        new AlertDialog.Builder(this).setTitle("Session audit").setMessage(text).setPositiveButton("Close",null).show();
    }
    @Override protected void onDestroy() {
        handler.removeCallbacksAndMessages(null);
        super.onDestroy();
    }
}
