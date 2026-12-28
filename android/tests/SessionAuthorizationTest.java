package org.remotecontrolmcp.android;

public final class SessionAuthorizationTest {
    public static void main(String[] args) {
        check(SessionAuthorization.allowsAttach(2000,true,false,false,1,2));
        check(!SessionAuthorization.allowsAttach(10000,true,false,false,1,2));
        check(!SessionAuthorization.allowsAttach(0,true,false,false,1,2));
        check(!SessionAuthorization.allowsAttach(2000,false,false,false,1,2));
        check(!SessionAuthorization.allowsAttach(2000,true,true,false,1,2));
        check(!SessionAuthorization.allowsAttach(2000,true,false,true,1,2));
        check(!SessionAuthorization.allowsAttach(2000,true,false,false,2,2));
        check(SessionAuthorization.allowsCommand(12345,12345,false,1,2));
        check(!SessionAuthorization.allowsCommand(10000,12345,false,1,2));
        check(!SessionAuthorization.allowsCommand(2000,2000,false,1,2));
        check(!SessionAuthorization.allowsCommand(12345,12345,true,1,2));
        check(!SessionAuthorization.allowsCommand(12345,12345,false,2,2));
        System.out.println("12 Binder identity/session authorization checks passed");
    }
    private static void check(boolean value){if(!value)throw new AssertionError();}
}
