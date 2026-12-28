package org.remotecontrolmcp.android;

/** Kernel-caller identity and active-session checks, separate from transport. */
final class SessionAuthorization {
    static boolean allowsAttach(int callerUid,boolean active,boolean used,boolean closed,long now,long deadline) {
        return callerUid==2000 && active && !used && !closed && now<deadline;
    }
    static boolean allowsCommand(int callerUid,int appUid,boolean closed,long now,long deadline) {
        return appUid>=10000 && callerUid==appUid && !closed && now<deadline;
    }
}
