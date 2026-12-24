package dev.magnetite.bridge.logging;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.util.Set;
import org.apache.logging.log4j.Level;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.core.LogEvent;
import org.apache.logging.log4j.core.appender.AbstractAppender;
import org.apache.logging.log4j.core.config.AbstractConfiguration;
import org.apache.logging.log4j.core.config.ConfigurationSource;
import org.apache.logging.log4j.core.config.Configurator;
import org.apache.logging.log4j.core.config.LoggerConfig;
import org.apache.logging.log4j.core.config.Property;
import org.apache.logging.log4j.message.Message;
import org.apache.logging.log4j.message.SimpleMessage;
import org.jspecify.annotations.Nullable;

/** Sends Log4j events to the Rust log downcall. */
public final class NativeAppender extends AbstractAppender {

    private static final Set<String> UNPREFIXED = Set.of("", "global", NativeLogHandler.SERVER_LOGGER);

    /** The host call that logs a line with a thread name. */
    static final int CALL = 173;

    private static final String DOWNLOADS = "org.apache.http";
    // The numbers of the JUL levels.
    private static final int SEVERE = 1000;
    private static final int WARNING = 900;
    private static final int INFO = 800;
    private static final int FINE = 500;

    private NativeAppender() {
        super("Magnetite", null, null, true, Property.EMPTY_ARRAY);
    }

    /** The setup that logs everything through Rust. */
    private static final class Setup extends AbstractConfiguration {

        private Setup() {
            super(null, ConfigurationSource.NULL_SOURCE);
        }

        @Override
        protected void doConfigure() {
            setName("Magnetite");
            NativeAppender appender = new NativeAppender();
            appender.start();
            addAppender(appender);
            LoggerConfig root = getRootLogger();
            root.setLevel(Level.INFO);
            root.addAppender(appender, null, null);
            // The download client warns about every cookie.
            addLogger(DOWNLOADS, new LoggerConfig(DOWNLOADS, Level.ERROR, true));
        }
    }

    /** Makes Log4j use one setup for the server and all plugins. */
    static void install() {
        System.setProperty("log4j2.contextSelector",
                "org.apache.logging.log4j.core.selector.BasicContextSelector");
        System.setProperty("log4j2.shutdownHookEnabled", "false");
        Configurator.initialize(new Setup());
    }

    /** Logs a line of a java.util.logging logger. */
    static void log(String name, int level, String text, @Nullable Throwable thrown) {
        Message message = new SimpleMessage(text);
        LogManager.getLogger(name).log(level(level), message, thrown);
    }

    /** Maps the number of a JUL level to a Log4j level. */
    static Level level(int value) {
        if (value >= SEVERE) {
            return Level.ERROR;
        }
        if (value >= WARNING) {
            return Level.WARN;
        }
        if (value >= INFO) {
            return Level.INFO;
        }
        return value >= FINE ? Level.DEBUG : Level.TRACE;
    }

    /** Maps a Log4j level to a Rust level. */
    static int rustLevel(Level level) {
        if (level.isMoreSpecificThan(Level.ERROR)) {
            return 4;
        }
        if (level.isMoreSpecificThan(Level.WARN)) {
            return 3;
        }
        if (level.isMoreSpecificThan(Level.INFO)) {
            return 2;
        }
        return level.isMoreSpecificThan(Level.DEBUG) ? 1 : 0;
    }

    /** Returns the prefix, message and stack trace without a timestamp. */
    static String line(LogEvent event) {
        StringBuilder out = new StringBuilder();
        String name = event.getLoggerName();
        if (name != null && !UNPREFIXED.contains(name)) {
            out.append('[').append(name).append("] ");
        }
        out.append(event.getMessage().getFormattedMessage());
        Throwable thrown = event.getThrown();
        if (thrown != null) {
            StringWriter trace = new StringWriter();
            thrown.printStackTrace(new PrintWriter(trace));
            out.append(System.lineSeparator()).append(trace.toString().stripTrailing());
        }
        return out.toString();
    }

    // Rust does not know the names of Java threads.
    private static boolean named(int level, @Nullable String thread, String text) {
        if (thread == null || thread.isEmpty()) {
            return false;
        }
        byte[] line = new Wire.Writer().i32(level).text(thread).text(text).toBytes();
        return HostCall.ask(CALL, 0, line).ok();
    }

    @Override
    public void append(LogEvent event) {
        String text = line(event);
        try {
            int level = rustLevel(event.getLevel());
            if (ServerThread.isCurrent() || !named(level, event.getThreadName(), text)) {
                Native.log(level, text);
            }
        } catch (Throwable t) {
            System.err.println(text);
        }
    }
}
