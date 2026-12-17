package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.text.Component;
import org.bukkit.GameMode;
import org.bukkit.plugin.Plugin;

/** Settings of the running server that plugins read and change. */
final class LiveSettings {

    /** Blocks around the spawn only operators change. */
    static final int SPAWN_PROTECTION = 4;
    /** Minutes until an idle player is kicked. */
    static final int IDLE_TIMEOUT = 5;
    /** Seconds until an empty server pauses. */
    static final int PAUSE_SECONDS = 6;
    /** The world players without a bed appear in. */
    static final int RESPAWN_WORLD = 11;

    private static final int GAME_MODE = 7;
    private static final int SETTINGS = 16;
    private static final int RUNNING = 25;
    private static final int MOTD = 26;
    private static final int SAVE_PLAYERS = 9;
    private static final int KEEP_AWAKE = 10;

    // Values without a running server by setting number.
    private final int[] kept = new int[RESPAWN_WORLD + 1];
    private final Set<Plugin> awake = ConcurrentHashMap.newKeySet();
    private volatile Component message;

    LiveSettings(ServerConfig config) {
        kept[SPAWN_PROTECTION] = config.integer("spawn-protection", 16);
        kept[IDLE_TIMEOUT] = config.integer("player-idle-timeout", 0);
        kept[PAUSE_SECONDS] = config.integer("pause-when-empty-seconds", 60);
        kept[GAME_MODE] = gameModeId(config.gameMode());
        message = Text.fromLegacy(config.string("motd", "A Minecraft Server"));
    }

    @SuppressWarnings("deprecation")
    private static int gameModeId(GameMode mode) {
        return mode.getValue();
    }

    /** The game mode of new players. */
    @SuppressWarnings("deprecation")
    GameMode gameMode() {
        GameMode mode = GameMode.getByValue(get(GAME_MODE));
        return mode != null ? mode : GameMode.SURVIVAL;
    }

    /** Changes the game mode of new players. */
    void gameMode(GameMode mode) {
        set(GAME_MODE, gameModeId(mode));
    }

    // The state record of the host.
    private static HostCall.Result running() {
        return HostCall.ask(HostCall.SERVER, 0, new Wire.Writer().i32(RUNNING).toBytes());
    }

    private static void write(int setting, int value) {
        if (HostCall.available()) {
            HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(SETTINGS).i32(setting).i32(value).toBytes());
        }
    }

    /** True while the empty server pauses. */
    boolean paused() {
        if (!HostCall.available()) {
            return false;
        }
        HostCall.Result r = running();
        return r.ok() && r.reader().i32() != 0;
    }

    /** Reads one setting. */
    int get(int setting) {
        if (!HostCall.available()) {
            return kept[setting];
        }
        HostCall.Result r = running();
        if (!r.ok()) {
            return kept[setting];
        }
        Wire.Reader in = r.reader();
        in.i32();
        int[] values = {in.i32(), in.i32(), in.i32(), in.i32(), in.i32(), in.i32()};
        return setting == RESPAWN_WORLD ? values[5] : values[setting - SPAWN_PROTECTION];
    }

    /** Writes one setting. */
    void set(int setting, int value) {
        kept[setting] = value;
        write(setting, value);
    }

    /** Saves every online player. */
    void savePlayers() {
        write(SAVE_PLAYERS, 1);
    }

    /** Lets an empty server pause as far as a plugin is concerned or keeps it running. */
    void allowPausing(Plugin plugin, boolean allowed) {
        boolean changed = allowed ? awake.remove(plugin) : awake.add(plugin);
        if (changed) {
            write(KEEP_AWAKE, awake.isEmpty() ? 0 : 1);
        }
    }

    /** The message of the server list. */
    Component motd() {
        if (!HostCall.available()) {
            return message;
        }
        HostCall.Result r = running();
        if (!r.ok()) {
            return message;
        }
        Wire.Reader in = r.reader();
        for (int i = 0; i < 7; i++) {
            in.i32();
        }
        String json = in.text();
        return json.isEmpty() ? message : Text.fromJson(json);
    }

    /** Shows another message in the server list until the saved one changes. */
    void motd(Component motd) {
        message = motd;
        sendMotd(1, Text.toJson(motd));
    }

    /** Changes the saved message of the server list. */
    void motd(String legacy) {
        message = Text.fromLegacy(legacy);
        sendMotd(0, legacy);
    }

    private static void sendMotd(int kind, String text) {
        if (HostCall.available()) {
            HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(MOTD).i32(kind).text(text).toBytes());
        }
    }
}
