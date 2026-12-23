package dev.magnetite.api;

import dev.magnetite.api.block.BlockBatch;
import dev.magnetite.api.map.MapService;
import dev.magnetite.api.metrics.MetricsService;
import dev.magnetite.api.packet.PacketService;
import dev.magnetite.api.snapshot.SnapshotService;
import dev.magnetite.api.threading.ThreadingService;
import dev.magnetite.api.tile.TileService;
import org.bukkit.World;

/** The Magnetite server and root of every Magnetite service. Thread-safe. */
public interface MagnetiteServer {

    /** Returns the Magnetite build version string. */
    String version();

    /** Returns the network protocol version of the Minecraft release the server speaks. */
    int protocolVersion();

    /** Returns the world data version of the Minecraft release the server speaks. */
    int dataVersion();

    /** Returns the tick in progress. */
    long currentTick();

    /** Returns thread and lease introspection. */
    ThreadingService threading();

    /** Returns the Lattice tile service. */
    TileService tiles();

    /** Returns the snapshot service for thread safe consistent reads. */
    SnapshotService snapshots();

    /** Returns the service for packet listeners and raw sends. */
    PacketService packets();

    /** Returns the service that draws on maps. */
    MapService maps();

    /** Returns tick, phase, tile and plugin metrics. */
    MetricsService metrics();

    /** Starts a native bulk block edit in a world. */
    BlockBatch blockBatch(World world);
}
