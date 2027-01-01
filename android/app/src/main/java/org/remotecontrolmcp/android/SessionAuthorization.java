package org.remotecontrolmcp.android;

/** Kernel-caller identity and active-session checks, separate from transport. */
final class SessionAuthorization {
    static boolean allowsAttach(int callerUid,boolean active,boolean used,boolean closed) {
        return callerUid==2000 && active && !used && !closed;
    }
    static boolean allowsCommand(int callerUid,int appUid,boolean closed) {
        return appUid>=10000 && callerUid==appUid && !closed;
    }
}
