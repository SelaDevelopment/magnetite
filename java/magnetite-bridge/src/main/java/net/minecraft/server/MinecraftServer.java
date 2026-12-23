// Magnetite's own server object under the Minecraft name. Not Mojang code.
package net.minecraft.server;

import com.mojang.datafixers.DataFixer;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.vanilla.Generation;
import dev.magnetite.bridge.vanilla.VanillaRuntime;
import java.net.InetSocketAddress;
import net.minecraft.core.RegistryAccess;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.network.ServerConnectionListener;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.debug.ServerDebugSubscribers;
import net.minecraft.util.thread.ReentrantBlockableEventLoop;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.CraftWorld;
import org.jspecify.annotations.Nullable;

/** The server object packet plugins start from. */
public abstract class MinecraftServer extends ReentrantBlockableEventLoop<TickTask> {

    /** The current server tick. */
    public static volatile int currentTick;

    /** The Bukkit server. */
    public final CraftServer server;
    private final ServerConnectionListener connection;
    /** When the next tick is due. Plugins push it back during long work. */
    private long nextTickTimeNanos = System.nanoTime();
    private volatile @Nullable StructureTemplateManager structures;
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

    /** Returns the registries clients get. */
    public RegistryAccess.Frozen registryAccess() {
        return VanillaRuntime.registries();
    }

    /** Returns what updates data of older versions. */
    public DataFixer getFixerUpper() {
        return DataFixers.getDataFixer();
    }

    /** Returns when the next tick is due. */
    public long getNextTickTime() {
        return nextTickTimeNanos;
    }

    /** Returns the structure templates of the server. */
    public StructureTemplateManager getStructureManager() {
        StructureTemplateManager known = structures;
        if (known == null) {
            known = Generation.templates(this);
            structures = known;
        }
        return known;
    }

    /** Returns the structure templates. */
    public StructureTemplateManager getStructureTemplateManager() {
        return getStructureManager();
    }

    /** Returns the level of a dimension. */
    public @Nullable ServerLevel getLevel(ResourceKey<Level> dimension) {
        Identifier id = dimension.identifier();
        return Bukkit.getWorld(new NamespacedKey(id.getNamespace(), id.getPath())) instanceof CraftWorld world
                ? world.getHandle() : null;
    }

    /** Returns the level of every world. */
    public Iterable<ServerLevel> getAllLevels() {
        return Bukkit.getWorlds().stream().map(world -> ((CraftWorld) world).getHandle()).toList();
    }

    /** Returns the scoreboard of plugin entities. */
    public ServerScoreboard getScoreboard() {
        ServerScoreboard known = scoreboard;
        if (known == null) {
            known = new ServerScoreboard(this);
            scoreboard = known;
        }
        return known;
    }

    /** Returns who gets debug data. */
    public ServerDebugSubscribers debugSubscribers() {
        ServerDebugSubscribers known = debugSubscribers;
        if (known == null) {
            known = new ServerDebugSubscribers(this);
            debugSubscribers = known;
        }
        return known;
    }

    /** Returns the current server tick. */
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
