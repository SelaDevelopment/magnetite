package dev.magnetite.bridge.logging;

import dev.magnetite.bridge.Native;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.util.Set;
import java.util.logging.Formatter;
import java.util.logging.Handler;
import java.util.logging.Level;
import java.util.logging.LogManager;
import java.util.logging.LogRecord;
import java.util.logging.Logger;

/** Sends java.util.logging records to the Rust log downcall. */
public final class NativeLogHandler extends Handler {

    /** Name of the server logger, the same as on Paper. */
    public static final String SERVER_LOGGER = "Minecraft";

    private static final Set<String> UNPREFIXED = Set.of("", "global", SERVER_LOGGER);

    private final Formatter lines = new LineFormatter();

    private NativeLogHandler() {
    }

    /** Replaces every root handler with this one. Called once by the bootstrap. */
    public static void install() {
        LogManager.getLogManager().reset();
        Logger root = Logger.getLogger("");
        root.setLevel(Level.INFO);
        root.addHandler(new NativeLogHandler());
    }

    /** Maps a JUL level to a Rust level. */
    public static int rustLevel(Level level) {
        int value = level.intValue();
        if (value >= Level.SEVERE.intValue()) {
            return 4;
        }
        if (value >= Level.WARNING.intValue()) {
            return 3;
        }
        if (value >= Level.INFO.intValue()) {
            return 2;
        }
        if (value >= Level.FINE.intValue()) {
            return 1;
        }
        return 0;
    }

    @Override
    public void publish(LogRecord record) {
        if (!isLoggable(record)) {
            return;
        }
        String text;
        try {
            text = lines.format(record);
        } catch (RuntimeException e) {
            text = String.valueOf(record.getMessage());
        }
        try {
            Native.log(rustLevel(record.getLevel()), text);
        } catch (Throwable t) {
            System.err.println(text);
        }
    }

    @Override
    public void flush() {
        // Rust owns buffering.
    }

    @Override
    public void close() {
        // Nothing to release.
    }

    /** Prefix, message and stack trace without a timestamp, which Rust adds. */
    private static final class LineFormatter extends Formatter {
        @Override
        public String format(LogRecord record) {
            StringBuilder out = new StringBuilder();
            String name = record.getLoggerName();
            if (name != null && !UNPREFIXED.contains(name)) {
                out.append('[').append(name).append("] ");
            }
            out.append(formatMessage(record));
            Throwable thrown = record.getThrown();
            if (thrown != null) {
                StringWriter trace = new StringWriter();
                thrown.printStackTrace(new PrintWriter(trace));
                out.append(System.lineSeparator()).append(trace.toString().stripTrailing());
            }
            return out.toString();
        }
    }
}
