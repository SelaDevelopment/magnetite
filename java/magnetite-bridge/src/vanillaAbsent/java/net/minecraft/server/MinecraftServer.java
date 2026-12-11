// Minecraft-free server object under the Minecraft name, used only without Mojang's server jar. Not Mojang code.
package net.minecraft.server;

import java.net.InetSocketAddress;
import net.minecraft.server.network.ServerConnectionListener;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.CraftServer;

/** The server object plugins find by name, with the connection listener packet plugins hook. */
public abstract class MinecraftServer {

    /** The Bukkit server. */
    public final CraftServer server;
    private final ServerConnectionListener connection;

    /** Makes the server object. */
    protected MinecraftServer(CraftServer server) {
        this.server = server;
        String ip = server.getIp();
        int port = server.getPort();
        this.connection = new ServerConnectionListener(
                ip.isEmpty() ? new InetSocketAddress(port) : new InetSocketAddress(ip, port));
    }

    /** Returns the running server object. */
    public static MinecraftServer getServer() {
        if (Bukkit.getServer() instanceof CraftServer craft) {
            return craft.getServer();
        }
        throw new IllegalStateException("The server is not running");
    }

    /** Returns the connection listener. */
    public ServerConnectionListener getConnection() {
        return connection;
    }

    /** Returns the current tick. */
    public int getTickCount() {
        return Bukkit.getCurrentTick();
    }

    /** Tells whether the server runs. */
    public boolean isRunning() {
        return Bukkit.getServer() != null;
    }
}
