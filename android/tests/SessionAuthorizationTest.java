package org.remotecontrolmcp.android;

public final class SessionAuthorizationTest {
    public static void main(String[] args) {
        check(SessionAuthorization.allowsAttach(2000,true,false,false));
        check(!SessionAuthorization.allowsAttach(10000,true,false,false));
        check(!SessionAuthorization.allowsAttach(0,true,false,false));
        check(!SessionAuthorization.allowsAttach(2000,false,false,false));
        check(!SessionAuthorization.allowsAttach(2000,true,true,false));
        check(!SessionAuthorization.allowsAttach(2000,true,false,true));
        check(SessionAuthorization.allowsCommand(12345,12345,false));
        check(!SessionAuthorization.allowsCommand(10000,12345,false));
        check(!SessionAuthorization.allowsCommand(2000,2000,false));
        check(!SessionAuthorization.allowsCommand(12345,12345,true));
        check(!SessionAuthorization.allowsCommand(0,12345,false));
        check(!SessionAuthorization.allowsCommand(9999,9999,false));
        System.out.println("12 Binder identity/session authorization checks passed");
    }
    private static void check(boolean value){if(!value)throw new AssertionError();}
}
