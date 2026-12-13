package dev.magnetite.bridge.logging;

import dev.magnetite.bridge.server.Text;
import net.kyori.adventure.text.logger.slf4j.ComponentLogger;
import net.kyori.adventure.text.logger.slf4j.ComponentLoggerProvider;
import org.slf4j.LoggerFactory;

/** Component loggers that keep colors, which the Rust console shows like Paper's. */
public final class ConsoleComponentLoggers implements ComponentLoggerProvider {

    @Override
    public ComponentLogger logger(LoggerHelper helper, String name) {
        return helper.delegating(LoggerFactory.getLogger(name), Text::toConsole);
    }
}
