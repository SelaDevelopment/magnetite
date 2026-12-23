// Magnetite class under the Spigot name plugins look up. Not Spigot or Paper code.
package org.spigotmc;

import java.io.File;
import org.bukkit.configuration.file.YamlConfiguration;

/** The server wide Spigot settings plugins read. */
public final class SpigotConfig {

    /** Whether players come through a proxy that forwards the legacy way. */
    public static final boolean bungee = "bungeecord".equals(System.getProperty("magnetite.proxy"));
    /** The settings of spigot.yml with the proxy mode of this server. */
    public static final YamlConfiguration config = load();
    /** The script the restart command runs. */
    public static final String restartScript = config.getString("settings.restart-script", "./start.sh");
    /** What players read when the server restarts. */
    public static final String restartMessage = config.getString("messages.restart", "Server is restarting");

    private SpigotConfig() {
    }

    private static YamlConfiguration load() {
        YamlConfiguration read = YamlConfiguration.loadConfiguration(
                new File(System.getProperty("magnetite.server-dir", "."), "spigot.yml"));
        read.set("settings.bungeecord", bungee);
        return read;
    }
}
