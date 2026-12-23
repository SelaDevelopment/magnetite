package dev.magnetite.bridge.logging;

import java.util.logging.Formatter;
import java.util.logging.Handler;
import java.util.logging.Level;
import java.util.logging.LogManager;
import java.util.logging.LogRecord;
import java.util.logging.Logger;
import java.util.logging.SimpleFormatter;

/** Hands java.util.logging records to Log4j. */
public final class NativeLogHandler extends Handler {

    /** Name of the server logger. */
    public static final String SERVER_LOGGER = "Minecraft";

    private final Formatter lines = new SimpleFormatter();

    private NativeLogHandler() {
    }

    /** Replaces every root handler with this one. Called once by the bootstrap. */
    public static void install() {
        NativeAppender.install();
        LogManager.getLogManager().reset();
        Logger root = Logger.getLogger("");
        root.setLevel(Level.INFO);
        root.addHandler(new NativeLogHandler());
    }

    @Override
    public void publish(LogRecord record) {
        if (!isLoggable(record)) {
            return;
        }
        String text;
        try {
            text = lines.formatMessage(record);
        } catch (RuntimeException e) {
            text = String.valueOf(record.getMessage());
        }
        String name = record.getLoggerName();
        NativeAppender.log(name == null ? "" : name, record.getLevel().intValue(), text, record.getThrown());
    }

    @Override
    public void flush() {
        // Rust owns buffering.
    }

    @Override
    public void close() {
        // Nothing to release.
    }
}
