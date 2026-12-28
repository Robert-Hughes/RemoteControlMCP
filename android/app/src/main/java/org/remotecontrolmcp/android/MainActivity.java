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
    private final Handler handler = new Handler(Looper.getMainLooper());
    private TextView status, secret, keyStatus;
    private CheckBox tunnel;
    private Button start, stop, importKey, enterKey, forgetKey;
    private EditText tunnelId;
    private boolean codeVisible;
    private boolean debugBuild;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        debugBuild = (getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        ScrollView scroll = new ScrollView(this);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        int pad = (int)(24 * getResources().getDisplayMetrics().density);
        layout.setPadding(pad, pad, pad, pad);
        layout.setOnApplyWindowInsetsListener((v, insets) -> {
            if (Build.VERSION.SDK_INT >= 30) {
                Insets system = insets.getInsets(WindowInsets.Type.systemBars());
                v.setPadding(pad + system.left, pad + system.top, pad + system.right, pad + system.bottom);
            }
            return insets;
        });
        TextView heading = new TextView(this);
        heading.setText("Remote Control MCP");
        heading.setTextSize(26);
        layout.addView(heading);
        TextView info = new TextView(this);
        info.setText("Disabled by default. An enabled session can capture the screen and operate navigation controls through a separately started ADB shell helper. Sessions expire after 24 hours. Never share the one-time setup code. Stop removes access.");
        info.setTextSize(16);
        layout.addView(info);
        if (debugBuild) {
            TextView warning = new TextView(this);
            warning.setText("Development build: an authorised ADB host can extract the local tunnel key. Use only a separate, revocable Android-specific credential, never the desktop tunnel key. A non-debuggable release remains available for later.");
            warning.setTextSize(14);
            warning.setTextColor(0xff9c3d10);
            layout.addView(warning);
        }
        tunnel = new CheckBox(this);
        tunnel.setText("Enable separately provisioned OpenAI tunnel");
        tunnel.setChecked(false);
        tunnel.setEnabled(true);
        layout.addView(tunnel);
        tunnelId = new EditText(this);
        tunnelId.setSingleLine();
        tunnelId.setHint("Android tunnel ID");
        tunnelId.setText(getSharedPreferences("tunnel", MODE_PRIVATE).getString("id", ""));
        layout.addView(tunnelId);
        keyStatus = new TextView(this);
        layout.addView(keyStatus);
        enterKey = new Button(this);
        enterKey.setText("Enter Android tunnel key");
        layout.addView(enterKey);
        enterKey.setOnClickListener(v -> enterKeyDirectly());
        importKey = new Button(this);
        importKey.setText("Import Android tunnel key");
        layout.addView(importKey);
        forgetKey = new Button(this);
        forgetKey.setText("Forget tunnel key");
        layout.addView(forgetKey);
        start = new Button(this);
        start.setText("Start session");
        layout.addView(start);
        stop = new Button(this);
        stop.setText("Stop session");
        layout.addView(stop);
        status = new TextView(this);
        status.setTextSize(16);
        layout.addView(status);
        secret = new TextView(this);
        secret.setTextIsSelectable(true);
        secret.setTextSize(14);
        layout.addView(secret);
        Button audit = new Button(this);
        audit.setText("View recent audit");
        layout.addView(audit);
        audit.setOnClickListener(v -> showAudit());
        if (debugBuild) {
            Button diagnostic = new Button(this);
            diagnostic.setText("Native runtime diagnostics");
            layout.addView(diagnostic);
            diagnostic.setOnClickListener(v -> runNativeDiagnostics(diagnostic));
        }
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
            if (Build.VERSION.SDK_INT >= 33 &&
                    checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS}, 11);
                return;
            }
            if (tunnel.isChecked()) {
                String id = tunnelId.getText().toString().trim();
                if (!id.matches("[A-Za-z0-9_-]{1,128}") || !new File(getFilesDir(),"tunnel.key").isFile()) {
                    Toast.makeText(this,"Enter a separate Android tunnel ID and import its key first",Toast.LENGTH_LONG).show();
                    return;
                }
                getSharedPreferences("tunnel", MODE_PRIVATE).edit().putString("id", id).apply();
                new AlertDialog.Builder(this).setTitle("Enable remote tunnel?")
                        .setMessage(debugBuild
                                ? "This development build is debuggable. Authorised ADB hosts can extract its key and potentially reuse it until revoked. Confirm you are using a separate, revocable Android tunnel key, not the desktop key. Stop removes active access; revoke the key at OpenAI to invalidate it."
                                : "This permits authenticated remote MCP calls during this session. You can stop access from this app or its persistent notification.")
                        .setPositiveButton(debugBuild ? "Accept risk and start" : "Start", (d,w) -> startSession(true))
                        .setNegativeButton("Cancel", null).show();
            } else startSession(false);
        });
        stop.setOnClickListener(v -> stopService(new Intent(this, RemoteService.class)));
        handler.post(new Runnable() {
            public void run() {
                setTextIfChanged(status, RemoteService.status + "\n" + RemoteService.tunnelStatus);
                String code = RemoteService.setupCode;
                setTextIfChanged(secret, code.isEmpty() ? "" : "One-time ADB helper setup code:\n" + code);
                // Avoid copying even the ephemeral setup token into screenshots or recents.
                if (codeVisible != !code.isEmpty()) {
                    codeVisible = !code.isEmpty();
                    if (!codeVisible) getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
                    else getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
                }
                boolean hasKey = new File(getFilesDir(),"tunnel.key").isFile();
                setTextIfChanged(keyStatus, hasKey ? "Android tunnel key imported" : "No Android tunnel key");
                start.setEnabled(!RemoteService.running);
                stop.setEnabled(RemoteService.running);
                tunnel.setEnabled(!RemoteService.running);
                tunnelId.setEnabled(!RemoteService.running && tunnel.isChecked());
                enterKey.setEnabled(!RemoteService.running && tunnel.isChecked() && !hasKey);
                importKey.setEnabled(!RemoteService.running && tunnel.isChecked() && !hasKey);
                forgetKey.setEnabled(!RemoteService.running && hasKey);
                handler.postDelayed(this, 500);
            }
        });
    }

    // A credential-free probe can
    // validate the runtime from the real app process/SELinux domain.
    private void runNativeDiagnostics(Button button) {
        if (!debugBuild || RemoteService.running) return;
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
                button.setEnabled(true);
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
    private void startSession(boolean withTunnel) {
        startForegroundService(new Intent(this, RemoteService.class).setAction(RemoteService.START)
                .putExtra("tunnel", withTunnel).putExtra("debugRiskAccepted", withTunnel && debugBuild));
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
            text = new String(data,java.nio.charset.StandardCharsets.UTF_8);
        } catch(IOException ignored) { }
        new AlertDialog.Builder(this).setTitle("Session audit").setMessage(text).setPositiveButton("Close",null).show();
    }
    @Override protected void onDestroy() {
        handler.removeCallbacksAndMessages(null);
        super.onDestroy();
    }
}
