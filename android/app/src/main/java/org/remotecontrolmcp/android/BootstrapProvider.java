package org.remotecontrolmcp.android;

import android.content.*;
import android.database.Cursor;
import android.net.*;
import android.os.*;
import java.io.*;
import java.util.concurrent.atomic.AtomicBoolean;

/** Narrow Binder rendezvous. Shell UID is confirmed by kernel on the actual call. */
public final class BootstrapProvider extends ContentProvider {
    private static final Object lock=new Object();
    private static Session active;

    static void activate(File directory) {
        synchronized(lock) {
            if(active!=null)throw new IllegalStateException("Session already active");
            active=new Session(directory);
        }
    }
    static void deactivate() {
        Session old;
        synchronized(lock){old=active;active=null;}
        if(old!=null)old.close();
    }

    @Override public Bundle call(String method,String arg,Bundle extras) {
        if(!"attach".equals(method))
            throw new SecurityException("Shell UID required");
        synchronized(lock) {
            Session session=active;
            if(session==null || !SessionAuthorization.allowsAttach(Binder.getCallingUid(),RemoteService.running,session.used,session.closed.get(),SystemClock.elapsedRealtime(),session.deadline) || extras==null)
                throw new SecurityException("No waiting owner session");
            IBinder helper=extras.getBinder("helper");
            if(helper==null)throw new SecurityException("Missing helper callback");
            try {
                // Reverse transaction confirms the callback checks our actual app UID.
                long identity=Binder.clearCallingIdentity();
                Parcel request=Parcel.obtain(), reply=Parcel.obtain();
                try {
                    request.writeInterfaceToken(ShellBootstrap.DESCRIPTOR);
                    if(!helper.transact(ShellBootstrap.PING,request,reply,0))throw new SecurityException("Invalid helper");
                    reply.readException();
                    if(reply.readInt()!=2000)throw new SecurityException("Invalid helper reply");
                } finally { request.recycle();reply.recycle();Binder.restoreCallingIdentity(identity); }
                helper.linkToDeath(session::close,0);
            } catch(RemoteException e) {throw new SecurityException("Helper unavailable",e);}
            session.used=true;
            session.helper=helper;
            new Thread(session::relay,"Authenticated Binder relay").start();
            Bundle result=new Bundle();result.putBinder("session",session.token);return result;
        }
    }

    private static final class Session {
        final File directory;
        final long deadline=SystemClock.elapsedRealtime()+24*60*60*1000L;
        final AtomicBoolean closed=new AtomicBoolean();
        final Binder token=new Binder();
        volatile IBinder helper;
        volatile boolean used;
        volatile LocalSocket nativeSocket;
        volatile ParcelFileDescriptor responsePipe, requestPipe;
        Session(File directory){this.directory=directory;}

        void relay() {
            try(LocalSocket socket=new LocalSocket()) {
                nativeSocket=socket;
                if(closed.get())return;
                socket.connect(new LocalSocketAddress(new File(directory,"helper.sock").getAbsolutePath(),LocalSocketAddress.Namespace.FILESYSTEM));
                DataInputStream in=new DataInputStream(socket.getInputStream());
                DataOutputStream out=new DataOutputStream(socket.getOutputStream());
                while(!closed.get()&&SystemClock.elapsedRealtime()<deadline) {
                    int n=in.readInt();
                    if(n<1||n>ShellBootstrap.MAX_REQUEST)throw new IOException("Invalid request size");
                    byte[] bytes=new byte[n];in.readFully(bytes);
                    org.json.JSONObject command=new org.json.JSONObject(new String(bytes,java.nio.charset.StandardCharsets.UTF_8));
                    long uploadSize="stage_upload".equals(command.optString("operation")) ? command.optLong("size",-1) : 0;
                    if("stage_upload".equals(command.optString("operation")) && (uploadSize<0||uploadSize>100L*1024*1024))
                        throw new IOException("Invalid upload size");
                    ParcelFileDescriptor[] upload=ParcelFileDescriptor.createPipe();
                    if(upload!=null)requestPipe=upload[1];
                    Parcel request=Parcel.obtain(),reply=Parcel.obtain();
                    ParcelFileDescriptor pipe;
                    try {
                        request.writeInterfaceToken(ShellBootstrap.DESCRIPTOR);
                        request.writeInt(n);
                        request.writeLong(uploadSize);
                        request.writeTypedObject(upload[0],0);
                        if(!helper.transact(ShellBootstrap.EXECUTE,request,reply,0))throw new IOException("Binder rejected request");
                        reply.readException();
                        pipe=reply.readTypedObject(ParcelFileDescriptor.CREATOR);
                        if(pipe==null)throw new IOException("Missing Binder response");
                    } finally {
                        request.recycle();reply.recycle();
                        if(upload!=null)upload[0].close();
                    }
                    responsePipe=pipe;
                    if(upload!=null){
                        try(OutputStream target=new ParcelFileDescriptor.AutoCloseOutputStream(upload[1])){
                            target.write(bytes);
                            byte[] chunk=new byte[65536];
                            long remaining=uploadSize;
                            while(remaining>0){
                                int count=in.read(chunk,0,(int)Math.min(chunk.length,remaining));
                                if(count<0)throw new EOFException();
                                target.write(chunk,0,count);remaining-=count;
                            }
                            target.flush();
                        } finally{requestPipe=null;}
                    }
                    try(DataInputStream response=new DataInputStream(new ParcelFileDescriptor.AutoCloseInputStream(pipe))) {
                        int length=response.readInt();
                        if(length<1||length>ShellBootstrap.MAX_RESPONSE)throw new IOException("Invalid response size");
                        out.writeInt(length);
                        byte[] buf=new byte[8192];
                        for(int remaining=length;remaining>0;) {
                            int count=response.read(buf,0,Math.min(buf.length,remaining));
                            if(count<0)throw new EOFException();
                            out.write(buf,0,count);remaining-=count;
                        }
                        out.flush();
                    } finally {responsePipe=null;}
                }
            } catch(Exception ignored) {
                // No raw request or response data in log.
            } finally {close();}
        }
        void close() {
            if(!closed.compareAndSet(false,true))return;
            synchronized(lock) { if (active==this && RemoteService.running) {
                RemoteService.status="Shell helper disconnected; stop and restart to reattach"; RemoteService.waitingForHelper=false;
            } }
            LocalSocket socket=nativeSocket;if(socket!=null)try{socket.close();}catch(IOException ignored){}
            ParcelFileDescriptor pipe=responsePipe;if(pipe!=null)try{pipe.close();}catch(IOException ignored){}
            ParcelFileDescriptor input=requestPipe;if(input!=null)try{input.close();}catch(IOException ignored){}
            IBinder callback=helper;
            if(callback!=null)new Thread(()->{
                Parcel request=Parcel.obtain(),reply=Parcel.obtain();
                try{
                    request.writeInterfaceToken(ShellBootstrap.DESCRIPTOR);
                    callback.transact(ShellBootstrap.STOP,request,reply,0);
                }catch(Exception ignored){}finally{request.recycle();reply.recycle();}
            },"Binder helper stop").start();
        }
    }

    @Override public boolean onCreate(){return true;}
    @Override public Cursor query(Uri u,String[] p,String s,String[] a,String sort){throw new UnsupportedOperationException();}
    @Override public String getType(Uri u){throw new UnsupportedOperationException();}
    @Override public Uri insert(Uri u,ContentValues v){throw new UnsupportedOperationException();}
    @Override public int delete(Uri u,String s,String[] a){throw new UnsupportedOperationException();}
    @Override public int update(Uri u,ContentValues v,String s,String[] a){throw new UnsupportedOperationException();}
}
