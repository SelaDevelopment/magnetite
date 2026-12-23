// Magnetite's own server object under the Minecraft name. Not Mojang code.
package net.minecraft.server.dedicated;

import dev.magnetite.bridge.ServerThread;
import java.io.File;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.ServerInterface;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The concrete server object. */
public class DedicatedServer extends MinecraftServer implements ServerInterface {

    private volatile @Nullable DedicatedServerProperties properties;

    /** Creates the server object. */
    public DedicatedServer(CraftServer server) {
        super(server);
    }

    /** Tells whether this is a dedicated server. */
    public boolean isDedicatedServer() {
        return true;
    }

    /** Returns the settings of server.properties. */
    @Override
    public DedicatedServerProperties getProperties() {
        DedicatedServerProperties known = properties;
        if (known == null) {
            known = new DedicatedServerProperties(server.config().copy());
            properties = known;
        }
        return known;
    }

    @Override
    public DedicatedPlayerList getPlayerList() {
        return (DedicatedPlayerList) super.getPlayerList();
    }

    @Override
    public String getServerIp() {
        return getLocalIp();
    }

    @Override
    public int getServerPort() {
        return getPort();
    }

    @Override
    public String getServerName() {
        return getMotd();
    }

    @Override
    public String getLevelIdName() {
        return getWorldData().getLevelName();
    }

    @Override
    public String getPluginNames() {
        StringBuilder out = new StringBuilder(server.getName()).append(" on Bukkit ").append(server.getBukkitVersion());
        String before = ": ";
        for (Plugin plugin : server.getPluginManager().getPlugins()) {
            out.append(before).append(plugin.getName()).append(' ').append(plugin.getPluginMeta().getVersion());
            before = "; ";
        }
        return out.toString();
    }

    @Override
    public String runCommand(String command) {
        StringBuilder answer = new StringBuilder();
        ServerThread.ask(() -> server.dispatchCommand(server.createCommandSender(message -> answer
                .append(PlainTextComponentSerializer.plainText().serialize(message)).append('\n')), command));
        return answer.toString();
    }

    /** Returns how many chunks away players see. */
    public int viewDistance() {
        return server.getViewDistance();
    }

    /** Returns how many chunks away the world lives. */
    public int simulationDistance() {
        return server.getSimulationDistance();
    }

    /** Sets how many players may be online. */
    public void setMaxPlayers(int count) {
        server.setMaxPlayers(count);
    }

    /** Returns how far from the spawn blocks are protected. */
    public int spawnProtectionRadius() {
        return server.getSpawnRadius();
    }

    /** Tells whether chunks are written without a cache. */
    public boolean forceSynchronousWrites() {
        return getProperties().syncChunkWrites;
    }

    /** Returns the folder of the plugins. */
    public File getPluginsFolder() {
        return server.getPluginsFolder();
    }
}
