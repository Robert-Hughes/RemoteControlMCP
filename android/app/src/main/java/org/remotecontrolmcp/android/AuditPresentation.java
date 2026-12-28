package org.remotecontrolmcp.android;

import java.time.Instant;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.util.Locale;

/** Render audit timestamps in local time, retaining only the newest bounded log tail. */
final class AuditPresentation {
    static String formatRecent(String tail, boolean truncated) {
        if (truncated) {
            int newline = tail.indexOf('\n');
            tail = newline < 0 ? "" : tail.substring(newline + 1);
        }
        DateTimeFormatter format = DateTimeFormatter.ofPattern("dd MMM yyyy, HH:mm:ss", Locale.getDefault())
                .withZone(ZoneId.systemDefault());
        StringBuilder output = new StringBuilder();
        for (String line : tail.split("\\R")) {
            if (line.isEmpty()) continue;
            int space = line.indexOf(' ');
            if (space <= 0) continue;
            try {
                Instant timestamp = Instant.ofEpochMilli(Long.parseLong(line.substring(0, space)));
                if (output.length() > 0) output.append("\n\n");
                output.append(format.format(timestamp)).append("\n").append(line.substring(space+1));
            } catch (RuntimeException ignored) {
                // Ignore malformed or partial records rather than exposing raw text.
            }
        }
        return output.length() == 0 ? "No recorded operations" : output.toString();
    }
    /** Most recent completed calls and lifecycle events, newest first. */
    static String formatSummary(String raw, boolean truncated) {
        if (truncated) {
            int newline=raw.indexOf('\n');
            raw=newline<0 ? "" : raw.substring(newline+1);
        }
        String[] lines=raw.split("\\R");
        StringBuilder output=new StringBuilder();
        int count=0;
        for (int i=lines.length-1;i>=0 && count<8;i--) {
            String line=lines[i];
            if (line.contains(" android request: ")) continue;
            String formatted=formatRecent(line,false);
            if (formatted.equals("No recorded operations")) continue;
            if (output.length()>0) output.append("\n\n");
            output.append(formatted.replace("android request result: ",""));
            count++;
        }
        return output.length()==0 ? "No recorded operations" : output.toString();
    }
}
