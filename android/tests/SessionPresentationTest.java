package org.remotecontrolmcp.android;
public final class SessionPresentationTest {
    public static void main(String[] args){
        check(false,"Disabled","Tunnel disabled","Stopped");
        check(true,"Waiting for ADB helper","Tunnel runtime ready; control-plane poll verified","Waiting for helper");
        check(true,"Shell helper connected","Tunnel runtime ready; control-plane poll verified","Connected");
        check(true,"Shell helper connected","Tunnel disabled","Local session connected");
        check(true,"Shell helper connected","Tunnel runtime starting","Connecting to tunnel");
        check(true,"Shell helper connected","Tunnel runtime ready; control-plane retrying","Tunnel reconnecting");
        check(true,"Shell helper connected","Tunnel stopped (exit 1)","Tunnel unavailable · helper connected");
        check(true,"Shell helper disconnected; stop and restart to reattach","Tunnel runtime ready; control-plane poll verified","Helper disconnected · restart");
        check(true,"Waiting for ADB helper","Tunnel stopped (exit 1)","Waiting for helper · tunnel unavailable");
        System.out.println("9 combined session status checks passed");
    }
    static void check(boolean running,String helper,String tunnel,String expected){
        String actual=SessionPresentation.describe(running,helper,tunnel);
        if(!actual.equals(expected))throw new AssertionError(actual+" != "+expected);
    }
}
