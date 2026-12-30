package org.remotecontrolmcp.android;

import android.content.*;
import android.content.pm.*;
import android.net.Uri;
import android.os.*;
import java.io.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;

/** Entry point loaded from installed APK by app_process under the existing ADB shell UID. */
public final class ShellBootstrap {
    static final String PACKAGE="org.remotecontrolmcp.android";
    static final String AUTHORITY=PACKAGE+".helper.bootstrap";
    static final String DESCRIPTOR=PACKAGE+".shell.v1";
    static final int EXECUTE=IBinder.FIRST_CALL_TRANSACTION, STOP=EXECUTE+1, PING=STOP+1;
    static final int MAX_REQUEST=4*1024*1024, MAX_RESPONSE=16*1024*1024;

    public static void main(String[] args) {
        try {
            run();
        } catch(Throwable e) {
            if(e instanceof java.lang.reflect.InvocationTargetException && e.getCause()!=null)e=e.getCause();
            // No raw exceptions/command payloads or credentials in logs.
            android.util.Log.e("RemoteControlMCP","Shell Binder bootstrap failed: "+e.getClass().getSimpleName());
            System.exit(1);
        }
    }

    private static void run() throws Exception {
        if (android.os.Process.myUid()!=2000) throw new SecurityException("shell UID required");
        if (Looper.myLooper()==null) Looper.prepareMainLooper();
        // A standalone app_process lacks an Application context. Obtain the system context
        // without LoadedApk.makeApplication/grant changes and use the actual shell package.
        Class<?> threadClass=Class.forName("android.app.ActivityThread");
        Object thread=threadClass.getMethod("systemMain").invoke(null);
        Context system=(Context)threadClass.getMethod("getSystemContext").invoke(thread);
        Context shell=system.createPackageContext("com.android.shell",0);
        ApplicationInfo app=shell.getPackageManager().getApplicationInfo(PACKAGE,0);
        ProviderInfo provider=shell.getPackageManager().resolveContentProvider(AUTHORITY,0);
        if (provider==null || !PACKAGE.equals(provider.packageName) || provider.applicationInfo.uid!=app.uid)
            throw new SecurityException("unexpected bootstrap provider");
        Broker broker=new Broker(app.uid,new File(app.nativeLibraryDir,"libandroid_helper.so"));
        try {
            Bundle offer=new Bundle();
            offer.putBinder("helper",broker);
            Bundle answer=attachProvider(app.uid,offer);
            if (answer==null || answer.getBinder("session")==null) throw new SecurityException("no active waiting session");
            IBinder session=answer.getBinder("session");
            session.linkToDeath(broker::close,0);
            // An app-side session binder is obtained through the explicitly addressed provider.
            // The helper checks the exact package UID on every app-to-helper Binder call.
            new Handler(Looper.getMainLooper()).postDelayed(broker::close,24*60*60*1000L);
            Looper.loop();
        } finally { broker.close(); }
    }

    // A standalone shell app_process does not have a normal application attribution.
    // Obtain the provider from the trusted ActivityManager and explicitly use our
    // actual shell UID/package rather than the system context's android package.
    private static Bundle attachProvider(int expectedUid,Bundle offer) throws Exception {
        Object manager=Class.forName("android.app.ActivityManager").getMethod("getService").invoke(null);
        Class<?> interfaceClass=Class.forName("android.app.IActivityManager");
        IBinder token=new Binder();
        Object holder;
        try {
            holder=interfaceClass.getMethod("getContentProviderExternal",String.class,int.class,IBinder.class,String.class)
                    .invoke(manager,AUTHORITY,0,token,"remotecontrolmcp");
        } catch(NoSuchMethodException older) {
            holder=interfaceClass.getMethod("getContentProviderExternal",String.class,int.class,IBinder.class)
                    .invoke(manager,AUTHORITY,0,token);
        }
        if(holder==null)throw new SecurityException("No bootstrap provider");
        try {
            ProviderInfo info=(ProviderInfo)holder.getClass().getField("info").get(holder);
            if(info==null || !PACKAGE.equals(info.packageName) || info.applicationInfo.uid!=expectedUid)
                throw new SecurityException("Provider identity mismatch");
            Object provider=holder.getClass().getField("provider").get(holder);
            Class<?> iface=Class.forName("android.content.IContentProvider");
            if(Build.VERSION.SDK_INT>=31) {
                AttributionSource.Builder builder=new AttributionSource.Builder(android.os.Process.myUid())
                        .setPackageName("com.android.shell");
                if(Build.VERSION.SDK_INT>=34) builder.setPid(android.os.Process.myPid());
                AttributionSource attribution=builder.build();
                return (Bundle)iface.getMethod("call",AttributionSource.class,String.class,String.class,String.class,Bundle.class)
                        .invoke(provider,attribution,AUTHORITY,"attach",null,offer);
            }
            // Older Android signatures vary; use only known positional variants,
            // fail closed rather than guessing a caller identity.
            try {
                return (Bundle)iface.getMethod("call",String.class,String.class,String.class,String.class,String.class,Bundle.class)
                        .invoke(provider,"com.android.shell",null,AUTHORITY,"attach",null,offer);
            } catch(NoSuchMethodException older) {
                try {
                    return (Bundle)iface.getMethod("call",String.class,String.class,String.class,String.class,Bundle.class)
                            .invoke(provider,"com.android.shell",AUTHORITY,"attach",null,offer);
                } catch(NoSuchMethodException old) {
                    return (Bundle)iface.getMethod("call",String.class,String.class,String.class,Bundle.class)
                            .invoke(provider,"com.android.shell","attach",null,offer);
                }
            }
        } finally {
            try {
                interfaceClass.getMethod("removeContentProviderExternalAsUser",String.class,IBinder.class,int.class)
                        .invoke(manager,AUTHORITY,token,0);
            } catch(NoSuchMethodException older) {
                interfaceClass.getMethod("removeContentProviderExternal",String.class,IBinder.class)
                        .invoke(manager,AUTHORITY,token);
            }
        }
    }
    static final class Broker extends Binder {
        final int appUid;
        final File binary;
        final long deadline=SystemClock.elapsedRealtime()+24*60*60*1000L;
        final AtomicBoolean closed=new AtomicBoolean();
        final ExecutorService worker=Executors.newSingleThreadExecutor();
        volatile java.lang.Process child;
        volatile DataOutputStream input;
        volatile DataInputStream output;
        volatile ParcelFileDescriptor pendingPipe, pendingInput;

        Broker(int appUid,File binary) { this.appUid=appUid;this.binary=binary; }

        @Override protected boolean onTransact(int code,Parcel data,Parcel reply,int flags) throws RemoteException {
            if (!SessionAuthorization.allowsCommand(Binder.getCallingUid(),appUid,closed.get(),SystemClock.elapsedRealtime(),deadline))
                throw new SecurityException("unexpected app UID or expired session");
            data.enforceInterface(DESCRIPTOR);
            if (code==PING) { reply.writeNoException(); reply.writeInt(2000); return true; }
            if (code==STOP) { reply.writeNoException(); close(); return true; }
            if (code!=EXECUTE) return super.onTransact(code,data,reply,flags);
            int requestSize=data.readInt();
            long size=data.readLong();
            ParcelFileDescriptor upload=data.readTypedObject(ParcelFileDescriptor.CREATOR);
            if (requestSize<1 || requestSize>MAX_REQUEST || upload==null || size<0 || size>100L*1024*1024)
                throw new IllegalArgumentException("Invalid request pipe size");
            synchronized(this) {
                if (pendingPipe!=null) throw new IllegalStateException("Another shell request is running");
                try {
                    ParcelFileDescriptor[] pipe=ParcelFileDescriptor.createPipe();
                    pendingPipe=pipe[1];
                    pendingInput=upload;
                    reply.writeNoException();
                    reply.writeTypedObject(pipe[0],Parcelable.PARCELABLE_WRITE_RETURN_VALUE);
                    worker.execute(()->execute(requestSize,pipe[1],upload,size));
                    return true;
                } catch(IOException e) {
                    throw new IllegalStateException("Could not create response pipe");
                }
            }
        }

        private void execute(int requestSize,ParcelFileDescriptor pipe,ParcelFileDescriptor upload,long uploadSize) {
            try (DataOutputStream response=new DataOutputStream(new ParcelFileDescriptor.AutoCloseOutputStream(pipe))) {
                if (closed.get()) return;
                if (child==null) {
                    java.lang.Process p=new ProcessBuilder(binary.getAbsolutePath(),"--binder-worker")
                            .redirectError(ProcessBuilder.Redirect.to(new File("/dev/null"))).start();
                    child=p;
                    input=new DataOutputStream(p.getOutputStream());
                    output=new DataInputStream(p.getInputStream());
                    if(closed.get()) { p.getOutputStream().close();return; }
                }
                // The entire bounded request is carried by a PFD, not a Binder parcel.
                // Parse the JSON before forwarding any extra raw upload; the Rust worker
                // validates typed parameters again. Both endpoints must agree on lengths.
                try(DataInputStream source=new DataInputStream(new ParcelFileDescriptor.AutoCloseInputStream(upload))){
                    byte[] request=new byte[requestSize];
                    source.readFully(request);
                    org.json.JSONObject command;
                    try { command=new org.json.JSONObject(new String(request,java.nio.charset.StandardCharsets.UTF_8)); }
                    catch(org.json.JSONException e){throw new IOException("Invalid request");}
                    boolean stage="stage_upload".equals(command.optString("operation"));
                    if ((stage && command.optLong("size",-1)!=uploadSize) || (!stage && uploadSize!=0))
                        throw new IOException("Invalid upload size");
                    input.writeInt(requestSize);input.write(request);input.flush();
                    byte[] chunk=new byte[65536];
                    long remaining=uploadSize;
                    while(remaining>0){
                        int count=source.read(chunk,0,(int)Math.min(chunk.length,remaining));
                        if(count<0)throw new EOFException();
                        input.write(chunk,0,count);remaining-=count;
                    }
                    input.flush();
                } finally{pendingInput=null;}
                int length=output.readInt();
                if(length<1||length>MAX_RESPONSE)throw new IOException("Invalid native response");
                response.writeInt(length);
                byte[] buf=new byte[8192];
                int remaining=length;
                while(remaining>0) {
                    int count=output.read(buf,0,Math.min(buf.length,remaining));
                    if(count<0)throw new EOFException();
                    response.write(buf,0,count);remaining-=count;
                }
                response.flush();
                synchronized(this) {if(pendingPipe==pipe)pendingPipe=null;}
            } catch(IOException ignored) {
                // EOF fails the calling private connection; no raw exception details.
                close();
            } finally {
                synchronized(this) { if(pendingPipe==pipe)pendingPipe=null; }
            }
        }

        void close() {
            if (!closed.compareAndSet(false,true)) return;
            // Close raw stdin first to signal shell worker EOF/cancel its process group.
            java.lang.Process process=child;
            if(process!=null) try { process.getOutputStream().close(); } catch(IOException ignored) {}
            ParcelFileDescriptor source=pendingInput;if(source!=null)try{source.close();}catch(IOException ignored){}
            ParcelFileDescriptor pipe=pendingPipe;
            if(pipe!=null)try{pipe.close();}catch(IOException ignored){}
            worker.shutdownNow();
            if(process!=null) {
                new Thread(()->{
                    try { if(!process.waitFor(6,TimeUnit.SECONDS)) process.destroyForcibly(); }
                    catch(InterruptedException e) { process.destroyForcibly(); }
                    System.exit(0);
                },"Shell worker stop").start();
            } else new Thread(()->{try{Thread.sleep(100);}catch(InterruptedException ignored){}System.exit(0);},"Shell broker stop").start();
        }
    }
}
