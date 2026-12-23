package dev.magnetite.bridge.logging;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.logging.Level;
import org.apache.logging.log4j.core.LogEvent;
import org.apache.logging.log4j.core.impl.Log4jLogEvent;
import org.apache.logging.log4j.message.SimpleMessage;
import org.junit.jupiter.api.Test;

/** Log lines on their way to Rust. */
class NativeAppenderTest {

    private static LogEvent event(String logger, String text) {
        return Log4jLogEvent.newBuilder().setLoggerName(logger).setMessage(new SimpleMessage(text)).build();
    }

    @Test
    void levelsKeepTheirWeight() {
        Level[] levels = {Level.FINEST, Level.FINE, Level.INFO, Level.WARNING, Level.SEVERE};
        for (int i = 0; i < levels.length; i++) {
            assertEquals(i, NativeAppender.rustLevel(NativeAppender.level(levels[i].intValue())));
        }
    }

    @Test
    void onlyPluginLoggersNameThemselves() {
        assertEquals("[Shop] opened", NativeAppender.line(event("Shop", "opened")));
        assertEquals("opened", NativeAppender.line(event(NativeLogHandler.SERVER_LOGGER, "opened")));
        assertEquals("opened", NativeAppender.line(event("", "opened")));
    }
}
