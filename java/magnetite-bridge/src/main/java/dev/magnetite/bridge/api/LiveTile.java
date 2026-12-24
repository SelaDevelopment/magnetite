package dev.magnetite.bridge.api;

import dev.magnetite.api.tile.Tile;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.concurrent.CompletableFuture;
import org.bukkit.Bukkit;
import org.bukkit.plugin.Plugin;

/** A tile that is read from Rust with every question. */
record LiveTile(MagnetiteWorld world, TilePos pos) implements Tile {

    private record Held(boolean active, int chunks, int entities, int players) {
    }

    private Held held() {
        Wire.Reader in = Tiles.look(TileCall.HELD, world.rustId(), pos.x(), pos.z());
        return new Held(in.i32() != 0, in.i32(), in.i32(), in.i32());
    }

    /** Tells whether the world of this tile is still there. */
    boolean isOpen() {
        return Bukkit.getWorld(world.getUID()) == world;
    }

    @Override
    public boolean isActive() {
        return held().active();
    }

    @Override
    public double msptAverage() {
        Wire.Reader in = Tiles.look(TileCall.TIME, world.rustId(), pos.x(), pos.z());
        return Double.longBitsToDouble(in.i64());
    }

    @Override
    public int loadedChunkCount() {
        return held().chunks();
    }

    @Override
    public int entityCount() {
        return held().entities();
    }

    @Override
    public int playerCount() {
        return held().players();
    }

    @Override
    public CompletableFuture<Void> execute(Plugin plugin, Runnable task) {
        return TileTasks.add(plugin, this, task);
    }
}
