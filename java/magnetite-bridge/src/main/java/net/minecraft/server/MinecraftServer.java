// Magnetite's own server object under the Minecraft name, ahead of Mojang's jar. Not Mojang code.
package net.minecraft.server;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.vanilla.VanillaRuntime;
import java.net.InetSocketAddress;
import net.minecraft.core.RegistryAccess;
import net.minecraft.server.network.ServerConnectionListener;
import net.minecraft.util.debug.ServerDebugSubscribers;
import net.minecraft.util.thread.ReentrantBlockableEventLoop;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.CraftServer;
import org.jspecify.annotations.Nullable;

/** The server object packet plugins start from. */
public abstract class MinecraftServer extends ReentrantBlockableEventLoop<TickTask> {

    /** The Bukkit server. */
    public final CraftServer server;
    private final ServerConnectionListener connection;
    private volatile @Nullable ServerScoreboard scoreboard;
    private volatile @Nullable ServerDebugSubscribers debugSubscribers;

    /** Creates the server object. */
    protected MinecraftServer(CraftServer server) {
        super("Server", false);
        this.server = server;
        String ip = server.getIp();
        int port = server.getPort();
        this.connection = new ServerConnectionListener(
                ip.isEmpty() ? new InetSocketAddress(port) : new InetSocketAddress(ip, port));
    }

    /** Returns the running server. */
    public static MinecraftServer getServer() {
        if (Bukkit.getServer() instanceof CraftServer craft) {
            return craft.getServer();
        }
        throw new IllegalStateException("The server is not running");
    }

    /** Returns the listener that holds the listening channels and the open connections. */
    public ServerConnectionListener getConnection() {
        return connection;
    }

    /** Returns the registries clients get, built from the same data Rust sends. */
    public RegistryAccess.Frozen registryAccess() {
        return VanillaRuntime.registries();
    }

    /** Returns the scoreboard of plugin entities, which is empty since Rust keeps the teams. */
    public ServerScoreboard getScoreboard() {
        ServerScoreboard known = scoreboard;
        if (known == null) {
            known = new ServerScoreboard(this);
            scoreboard = known;
        }
        return known;
    }

    /** Returns who gets debug data, which is nobody. */
    public ServerDebugSubscribers debugSubscribers() {
        ServerDebugSubscribers known = debugSubscribers;
        if (known == null) {
            known = new ServerDebugSubscribers(this);
            debugSubscribers = known;
        }
        return known;
    }

    /** Returns the current server tick, counted since startup. */
    public int getTickCount() {
        return Bukkit.getCurrentTick();
    }

    /** Tells whether the server still runs. */
    public boolean isRunning() {
        return Bukkit.getServer() != null;
    }

    @Override
    public void execute(Runnable task) {
        ServerThread.execute(task);
    }

    @Override
    public TickTask wrapRunnable(Runnable runnable) {
        return new TickTask(getTickCount(), runnable);
    }

    @Override
    protected boolean shouldRun(TickTask task) {
        return true;
    }

    @Override
    protected Thread getRunningThread() {
        return ServerThread.get();
    }
}
