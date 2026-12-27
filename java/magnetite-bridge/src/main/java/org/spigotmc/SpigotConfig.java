// Magnetite class under the Spigot name plugins look up. Not Spigot or Paper code.
package org.spigotmc;

import java.io.File;
import java.util.List;
import java.util.regex.Pattern;
import org.bukkit.configuration.file.YamlConfiguration;

/** The server wide Spigot settings plugins read. */
public final class SpigotConfig {

    /** Whether players come through a proxy that forwards the legacy way. */
    public static final boolean bungee = "bungeecord".equals(System.getProperty("magnetite.proxy"));
    private static final List<String> NOT_SAVED =
            List.of(System.getProperty("magnetite.not-saved", "").split(","));
    /** Whether player files are never written. */
    public static final boolean disablePlayerDataSaving = NOT_SAVED.contains("player data");
    /** Whether advancement progress is never written. */
    public static final boolean disableAdvancementSaving = NOT_SAVED.contains("advancements");
    /** Whether statistics are never written. */
    public static final boolean disableStatSaving = NOT_SAVED.contains("stats");
    /** The advancements nobody can earn. A star means all of them. */
    public static final List<String> disabledAdvancements =
            Pattern.compile(",").splitAsStream(System.getProperty("magnetite.disabled-advancements", ""))
                    .filter(name -> !name.isEmpty())
                    .toList();
    /** The settings of spigot.yml with those of this server. */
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
        read.set("players.disable-saving", disablePlayerDataSaving);
        read.set("advancements.disable-saving", disableAdvancementSaving);
        read.set("advancements.disabled", disabledAdvancements);
        read.set("stats.disable-saving", disableStatSaving);
        return read;
    }
}
