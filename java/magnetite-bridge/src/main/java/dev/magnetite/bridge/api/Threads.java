package dev.magnetite.bridge.api;

import dev.magnetite.api.threading.ExecutionContext;
import dev.magnetite.api.threading.Lease;
import dev.magnetite.api.threading.PluginMode;
import dev.magnetite.api.threading.ThreadingService;
import dev.magnetite.api.threading.TickPhase;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.bridge.Epoch;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.net.PlayerChannels;
import dev.magnetite.bridge.scheduler.AsyncThread;
import java.util.Objects;
import java.util.Optional;
import java.util.function.IntFunction;
import org.bukkit.World;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The threading service. */
final class Threads implements ThreadingService {

    private final IntFunction<@Nullable World> worlds;

    Threads(IntFunction<@Nullable World> worlds) {
        this.worlds = worlds;
    }

    @Override
    public ExecutionContext context() {
        if (Thread.currentThread() instanceof AsyncThread) {
            return ExecutionContext.ASYNC;
        }
        if (PlayerChannels.isNetworkThread()) {
            return ExecutionContext.NETWORK;
        }
        Here here = Here.now();
        if (!ServerThread.isCurrent()) {
            return here.network() ? ExecutionContext.NETWORK : ExecutionContext.OTHER;
        }
        if (here.phase() == TickPhase.GLOBAL) {
            return ExecutionContext.GLOBAL_PHASE;
        }
        return here.phase() == TickPhase.MAIN_WINDOW ? ExecutionContext.MAIN_WINDOW : ExecutionContext.SERVER_THREAD;
    }

    @Override
    public boolean isServerThread() {
        return ServerThread.isCurrent();
    }

    @Override
    public Thread serverThread() {
        return ServerThread.get();
    }

    @Override
    public Optional<Lease> currentLease() {
        return Optional.ofNullable(lease());
    }

    /** Returns what the calling thread may touch in the tick that runs. */
    @Nullable LiveLease lease() {
        if (!ServerThread.isCurrent()) {
            return null;
        }
        Here here = Here.now();
        TickPhase phase = here.phase();
        TileTasks.Work task = TileTasks.running();
        World world = task != null ? task.tile().world() : worlds.apply(here.world());
        if (phase == null || world == null) {
            return null;
        }
        TilePos tile = task != null ? task.tile().pos() : here.tile();
        // No two events and tile tasks have the same number.
        long turn = task != null ? -task.number() : Epoch.event();
        return new LiveLease(this, world, phase, tile, here.tile() != null, Native.currentTick(), turn);
    }

    @Override
    public Optional<TickPhase> currentPhase() {
        return Optional.ofNullable(Here.now().phase());
    }

    // Every Java plugin runs on the Server thread.
    @Override
    public PluginMode mode(Plugin plugin) {
        Objects.requireNonNull(plugin, "Plugin may not be null");
        return PluginMode.LEGACY;
    }
}
