package dev.magnetite.bridge.server;

import java.io.File;
import java.io.IOException;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Properties;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.GameMode;

/** Read only view of server.properties read once, with vanilla defaults for missing keys. */
public final class ServerConfig {

    private final Properties properties = new Properties();

    /** Reads server.properties from a folder, if it exists. */
    public ServerConfig(File folder, Logger logger) {
        File file = new File(folder, "server.properties");
        if (file.isFile()) {
            try (Reader reader = Files.newBufferedReader(file.toPath(), StandardCharsets.UTF_8)) {
                properties.load(reader);
            } catch (IOException | IllegalArgumentException e) {
                logger.log(Level.WARNING, "Could not read " + file.getPath(), e);
            }
        }
    }

    /** Returns a raw value, or the fallback when the key is missing. */
    public String string(String key, String fallback) {
        String value = properties.getProperty(key);
        return value == null ? fallback : value.trim();
    }

    /** Returns a whole number value, or the fallback when missing or invalid. */
    public int integer(String key, int fallback) {
        try {
            return Integer.parseInt(string(key, Integer.toString(fallback)));
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    /** Returns a boolean value, or the fallback when the key is missing. */
    public boolean bool(String key, boolean fallback) {
        String value = properties.getProperty(key);
        return value == null ? fallback : Boolean.parseBoolean(value.trim());
    }

    /** Returns the default game mode, survival when unknown. */
    public GameMode gameMode() {
        return switch (string("gamemode", "survival")) {
            case "creative", "1" -> GameMode.CREATIVE;
            case "adventure", "2" -> GameMode.ADVENTURE;
            case "spectator", "3" -> GameMode.SPECTATOR;
            default -> GameMode.SURVIVAL;
        };
    }
}
