package dev.magnetite.bridge.api;

import dev.magnetite.api.metrics.MetricsWindow;
import dev.magnetite.api.metrics.TileTiming;
import dev.magnetite.api.tile.Tile;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.api.tile.TileService;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Entity;

/** The tile service. */
final class Tiles implements TileService {

    /** Chunks along the edge of a tile. */
    static final int SIZE = 4;
    /** Chunks a lease reaches beyond its tile. */
    static final int HALO = 2;

    // Rust answers this when only the Server thread can look.
    private static final int NOT_NOW = -2;

    private final Threads threads;
    private final Metrics metrics;

    Tiles(Threads threads, Metrics metrics) {
        this.threads = threads;
        this.metrics = metrics;
    }

    /** Asks about tiles from any thread. */
    static Wire.Reader look(int what, int world, int... more) {
        HostCall.Result r = TileCall.ask(what, world, more);
        if (r.code() == NOT_NOW && !ServerThread.isCurrent()) {
            r = ServerThread.ask(() -> {
                // The next questions of this tick find the copy.
                TileCall.ask(TileCall.COPY, 0);
                return TileCall.ask(what, world, more);
            });
        }
        if (!r.ok()) {
            throw new IllegalStateException("The server knows nothing about the tiles");
        }
        return r.reader();
    }

    private static MagnetiteWorld known(World world) {
        if (!(world instanceof MagnetiteWorld known)) {
            throw new IllegalArgumentException("Not a world of this server");
        }
        return known;
    }

    @Override
    public int tileSize() {
        return SIZE;
    }

    @Override
    public int haloChunks() {
        return HALO;
    }

    @Override
    public Tile tile(World world, TilePos pos) {
        return new LiveTile(known(world), pos);
    }

    @Override
    public Tile tileAt(Location location) {
        return tile(location.getWorld(), TilePos.ofBlock(location.getBlockX(), location.getBlockZ(), SIZE));
    }

    @Override
    public Tile tileOf(Entity entity) {
        return tileAt(entity.getLocation());
    }

    @Override
    public boolean owns(Location location) {
        LiveLease lease = threads.lease();
        if (lease != null) {
            return lease.isWholeWorld() || lease.contains(location);
        }
        // Between two ticks nothing else runs.
        return ServerThread.isCurrent() && threads.currentPhase().isEmpty();
    }

    @Override
    public boolean owns(Entity entity) {
        return owns(entity.getLocation());
    }

    @Override
    public List<Tile> activeTiles(World world) {
        Wire.Reader in = look(TileCall.ACTIVE, known(world).rustId());
        List<Tile> out = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            out.add(tile(world, new TilePos(in.i32(), in.i32())));
        }
        return List.copyOf(out);
    }

    @Override
    public List<Tile> hottest(int limit) {
        List<Tile> out = new ArrayList<>();
        for (TileTiming tile : metrics.tiles(MetricsWindow.SECONDS_5, limit)) {
            World world = Bukkit.getWorld(tile.worldId());
            if (world != null) {
                out.add(tile(world, tile.pos()));
            }
        }
        return List.copyOf(out);
    }
}
