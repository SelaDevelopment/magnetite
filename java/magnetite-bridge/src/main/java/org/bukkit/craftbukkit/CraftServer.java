package org.bukkit.craftbukkit;

import dev.magnetite.bridge.EventFlags;
import dev.magnetite.bridge.server.MagnetiteServer;
import java.io.File;
import java.util.AbstractMap;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import net.minecraft.server.dedicated.DedicatedPlayerList;
import net.minecraft.server.dedicated.DedicatedServer;
import org.bukkit.World;
import org.bukkit.command.SimpleCommandMap;
import org.bukkit.entity.Player;
import org.bukkit.plugin.PluginManager;
import org.jspecify.annotations.Nullable;

/** The concrete server class. */
public final class CraftServer extends MagnetiteServer {

    /** The Minecraft server object. Packet plugins find it by its type through reflection. */
    private volatile @Nullable DedicatedServer console;

    /** The command map. Plugins find it by this name through reflection. */
    private final SimpleCommandMap commandMap;

    /** The plugin manager. Plugins find it by this name through reflection. */
    private final PluginManager pluginManager;

    /** The worlds by name. Plugins find them by this name through reflection. */
    private final Map<String, World> worlds = new AbstractMap<>() {
        @Override
        public Set<Entry<String, World>> entrySet() {
            Map<String, World> now = new LinkedHashMap<>();
            getWorlds().forEach(world -> now.put(world.getName(), world));
            return Collections.unmodifiableMap(now).entrySet();
        }
    };

    /** Creates the server. Use MagnetiteServer start instead. */
    public CraftServer(EventFlags flags, File pluginsFolder) {
        super(flags, pluginsFolder);
        this.commandMap = super.getCommandMap();
        this.pluginManager = super.getPluginManager();
    }

    /** Returns the Minecraft server object. */
    public DedicatedServer getServer() {
        DedicatedServer known = console;
        if (known == null) {
            throw new IllegalStateException("The server has not started");
        }
        return known;
    }

    /** Returns the players that are online. */
    public DedicatedPlayerList getHandle() {
        return getServer().getPlayerList();
    }

    /** Makes the Minecraft server object. */
    public void startConsole() {
        if (console == null) {
            console = new DedicatedServer(this);
        }
    }

    /** Sends every player its command list. */
    public void syncCommands() {
        for (Player player : getOnlinePlayers()) {
            player.updateCommands();
        }
    }

    /** Returns the command map. Command frameworks look it up on this exact class. */
    @Override
    public SimpleCommandMap getCommandMap() {
        return super.getCommandMap();
    }
}
