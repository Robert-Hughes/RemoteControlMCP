package org.remotecontrolmcp.android;

import java.util.Locale;
import java.util.TimeZone;

public final class AuditPresentationTest {
    public static void main(String[] args) {
        Locale.setDefault(Locale.UK);
        TimeZone.setDefault(TimeZone.getTimeZone("Europe/London"));
        check(AuditPresentation.formatRecent("0 ping completed\n1000 helper connected",false),
                "01 Jan 1970, 01:00:00\nping completed\n\n01 Jan 1970, 01:00:01\nhelper connected");
        check(AuditPresentation.formatRecent("partial record\n0 ping completed\n",true),
                "01 Jan 1970, 01:00:00\nping completed");
        check(AuditPresentation.formatRecent("",false),"No recorded operations");
        check(AuditPresentation.formatRecent("bad entry",false),"No recorded operations");
        System.out.println("4 audit presentation checks passed");
    }
    private static void check(String actual, String expected) {
        if (!actual.equals(expected)) throw new AssertionError(actual + " != " + expected);
    }
}
