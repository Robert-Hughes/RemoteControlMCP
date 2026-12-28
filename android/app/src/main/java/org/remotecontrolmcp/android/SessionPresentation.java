package org.remotecontrolmcp.android;

/** One concise status synthesized from the actual helper and tunnel states. */
final class SessionPresentation {
    static String describe(boolean running,String helper,String tunnel) {
        if(!running)return "Stopped";
        if(helper.contains("disconnected")||helper.contains("stopped"))return "Helper disconnected · restart";
        boolean helperConnected=helper.equals("Shell helper connected");
        boolean tunnelConnected=tunnel.equals("Tunnel runtime ready; control-plane poll verified");
        boolean local=tunnel.equals("Tunnel disabled");
        boolean tunnelFailed=tunnel.contains("could not start")||tunnel.contains("not configured")||tunnel.contains("stopped");
        boolean retrying=tunnel.contains("retrying");
        if(!helperConnected) {
            if(tunnelFailed)return "Waiting for helper · tunnel unavailable";
            if(retrying)return "Waiting for helper · tunnel retrying";
            if(helper.contains("Starting"))return "Starting session";
            return "Waiting for helper";
        }
        if(tunnelConnected)return "Connected";
        if(local)return "Local session connected";
        if(tunnelFailed)return "Tunnel unavailable · helper connected";
        if(retrying)return "Tunnel reconnecting";
        return "Connecting to tunnel";
    }
    static int color(String status) {
        if(status.equals("Connected")||status.equals("Local session connected"))return 0xff197044;
        if(status.contains("unavailable")||status.contains("disconnected"))return 0xffac2c26;
        if(status.equals("Stopped"))return 0xff536175;
        return 0xff98630b;
    }
}
