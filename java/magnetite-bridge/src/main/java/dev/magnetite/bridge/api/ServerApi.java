package dev.magnetite.bridge.api;

import dev.magnetite.api.MagnetiteServer;
import dev.magnetite.api.block.BlockBatch;
import dev.magnetite.api.map.MapService;
import dev.magnetite.api.metrics.MetricsService;
import dev.magnetite.api.snapshot.SnapshotService;
import dev.magnetite.api.threading.ThreadingService;
import dev.magnetite.api.tile.TileService;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.server.MagnetiteBuildInfo;
import dev.magnetite.bridge.server.MinecraftVersion;
import java.util.concurrent.Executor;
import java.util.function.IntFunction;
import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** What Magnetite.server returns. */
public final class ServerApi implements MagnetiteServer {

    private final Packets packets;
    private final Maps maps = new Maps();
    private final Metrics metrics;
    private final Snapshots snapshots;
    private final Threads threads;
    private final Tiles tiles;

    /** Creates the services of a server. Worlds are found by their Rust id. Captures end on the pool. */
    public ServerApi(Packets packets, IntFunction<@Nullable World> worlds, Executor pool) {
        this.packets = packets;
        this.metrics = new Metrics(worlds);
        this.snapshots = new Snapshots(worlds, pool);
        this.threads = new Threads(worlds);
        this.tiles = new Tiles(threads, metrics);
    }

    @Override
    public String version() {
        return MagnetiteBuildInfo.bridgeVersion();
    }

    @Override
    public int protocolVersion() {
        return MinecraftVersion.PROTOCOL;
    }

    @Override
    public int dataVersion() {
        return MinecraftVersion.DATA;
    }

    @Override
    public long currentTick() {
        return Native.currentTick();
    }

    @Override
    public Packets packets() {
        return packets;
    }

    @Override
    public MapService maps() {
        return maps;
    }

    @Override
    public ThreadingService threading() {
        return threads;
    }

    @Override
    public TileService tiles() {
        return tiles;
    }

    @Override
    public SnapshotService snapshots() {
        return snapshots;
    }

    @Override
    public MetricsService metrics() {
        return metrics;
    }

    @Override
    public BlockBatch blockBatch(World world) {
        return new Batch(world);
    }
}
