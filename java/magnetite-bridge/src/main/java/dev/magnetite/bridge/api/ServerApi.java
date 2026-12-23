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

    /** Creates the services of a server. Worlds are found by their Rust id. Captures end on the pool. */
    public ServerApi(Packets packets, IntFunction<@Nullable World> worlds, Executor pool) {
        this.packets = packets;
        this.metrics = new Metrics(worlds);
        this.snapshots = new Snapshots(worlds, pool);
    }

    private static UnsupportedOperationException planned(String service) {
        return new UnsupportedOperationException("The " + service + " service is not available yet");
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
        throw planned("threading");
    }

    @Override
    public TileService tiles() {
        throw planned("tile");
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
