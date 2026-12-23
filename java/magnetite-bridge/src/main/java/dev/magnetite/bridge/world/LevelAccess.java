package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.tile.TileTypes;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** What the Minecraft level of a world reads and writes in Rust. */
public final class LevelAccess {

    /** The saved data of one block entity. */
    public record Tile(int x, int y, int z, String kind, byte[] data) {
    }

    // Says that the vanilla update flags follow.
    private static final int WITH_FLAGS = 2;
    private static final int FLAGS_AT = 8;
    private static final int NEIGHBOR = 6;
    private static final int SHAPE = 7;
    private static final int SCHEDULE = 8;
    private static final int BLOCK_EVENT = 9;
    private static final int NEAR = 64;
    private static final int SECTIONS_READ = 0;
    private static final int SECTIONS_WRITE = 1;
    // Most chunks fit into this many bytes.
    private static final int SECTIONS_SIZE = 1 << 16;
    private static final int UNLOADED = -3;

    private LevelAccess() {
    }

    // Fails instead of guessing what a block is.
    private static int[] known(int[] found) {
        if (Arrays.stream(found).anyMatch(id -> id < 0)) {
            throw new IllegalStateException("The blocks of the world could not be read");
        }
        return found;
    }

    /** Reads the state of each position. */
    public static int[] states(World world, int[] positions) {
        return ServerThread.ask(() -> known(((MagnetiteWorld) world).blockStates(positions)));
    }

    /** New blocks of sections that go to Rust together. */
    public static final class SectionWrites {

        private Wire.Writer out = new Wire.Writer();
        private int count;

        /** Returns how many sections wait. */
        public int count() {
            return count;
        }

        /** Adds a section with the blocks the plugin saw and those it made in their network form. */
        public void add(int x, int y, int z, byte[] seen, byte[] made) {
            out.i32(x).i32(z).i32(y).bytes(seen).bytes(made);
            count++;
        }
    }

    /** Reads the blocks of every section of a chunk in their network form. Null when it is not loaded. */
    public static byte @Nullable [] sections(World world, int x, int z) {
        HostCall.Result r = HostCall.ask(HostCall.SECTIONS, ((MagnetiteWorld) world).rustId(),
                new Wire.Writer().i32(SECTIONS_READ).i32(x).i32(z).toBytes(), SECTIONS_SIZE);
        if (!r.ok() && r.code() != UNLOADED) {
            throw new IllegalStateException("The blocks of the world could not be read");
        }
        return r.ok() ? r.data() : null;
    }

    /** Puts the cells plugins changed into sections. */
    public static void setSections(World world, SectionWrites writes) {
        if (writes.count == 0) {
            return;
        }
        byte[] in = new Wire.Writer().i32(SECTIONS_WRITE).i32(writes.count).raw(writes.out.toBytes()).toBytes();
        writes.out = new Wire.Writer();
        writes.count = 0;
        if (!HostCall.call(HostCall.SECTIONS, ((MagnetiteWorld) world).rustId(), in).ok()) {
            throw new IllegalStateException("The sections of a plugin could not be written");
        }
    }

    /** Loads a chunk without holding up the Server thread. */
    public static CompletableFuture<Boolean> load(World world, int x, int z) {
        return ((MagnetiteWorld) world).loads().load(x, z, true);
    }

    /** Keeps a chunk loaded for a while. */
    public static void keep(World world, int x, int z) {
        ((MagnetiteWorld) world).loads().keep(x, z);
    }

    /** Reads the biome of each position. */
    public static List<NamespacedKey> biomes(World world, int[] positions) {
        int[] ids = ServerThread.ask(() -> known(WorldData.biomeIds((MagnetiteWorld) world, positions)));
        List<NamespacedKey> keys = WorldData.keys();
        return Arrays.stream(ids).mapToObj(keys::get).toList();
    }

    /** Sets biomes. A record is a position and the place of its biome in the list. */
    public static void setBiomes(World world, int[] records, List<NamespacedKey> biomes) {
        List<NamespacedKey> keys = WorldData.keys();
        int[] ids = biomes.stream().mapToInt(keys::indexOf).toArray();
        int[] out = records.clone();
        for (int i = 3; i < out.length; i += 4) {
            out[i] = ids[out[i]];
            if (out[i] < 0) {
                throw new IllegalArgumentException("Cannot set the biome to " + biomes.get(records[i]));
            }
        }
        WorldData.setBiomes((MagnetiteWorld) world, out);
    }

    /** Reads how far each heightmap reaches above the lowest block. The maps follow each other as Rust keeps them. */
    public static int @Nullable [][] heights(World world, int chunkX, int chunkZ) {
        return WorldData.heightmaps((MagnetiteWorld) world, chunkX, chunkZ);
    }

    /** Reads the sky light and the block light of every section of a chunk in turn. */
    public static byte @Nullable [][] light(World world, int chunkX, int chunkZ) {
        return WorldData.sectionLight((MagnetiteWorld) world, chunkX, chunkZ);
    }

    /** Sets a block with vanilla update flags. */
    public static void set(World world, int x, int y, int z, int state, int flags) {
        Native.setBlocks(((MagnetiteWorld) world).rustId(), new int[] {x, y, z, state},
                WITH_FLAGS | flags << FLAGS_AT);
    }

    private static void update(World world, int kind, int[] args) {
        Wire.Writer w = new Wire.Writer().i32(kind);
        for (int arg : args) {
            w.i32(arg);
        }
        HostCall.call(HostCall.WORLD_ACT, ((MagnetiteWorld) world).rustId(), w.toBytes());
    }

    /** Tells the blocks around one that it changed. A side below zero skips none. */
    public static void tellAround(World world, int x, int y, int z, int state, int skippedSide) {
        update(world, NEIGHBOR, new int[] {x, y, z, state, 0, skippedSide, 0, 0, 0, 0});
    }

    /** Tells a block that one next to it changed. */
    public static void tell(World world, int x, int y, int z, int state) {
        update(world, NEIGHBOR, new int[] {x, y, z, state, 1, -1, 0, 0, 0, 0});
    }

    /** Tells a block that one next to it changed. Fires no event. */
    public static void tellQuietly(World world, int x, int y, int z, int state) {
        update(world, NEIGHBOR, new int[] {x, y, z, state, 2, -1, 0, 0, 0, 0});
    }

    /** Fits a block to a changed one at its side. */
    public static void fit(World world, int[] at, int side, int[] changed, int state, int flags, int limit) {
        update(world, SHAPE, new int[] {at[0], at[1], at[2], state, changed[0], changed[1], changed[2], side, flags,
            limit});
    }

    /** Schedules a tick of a block or of its fluid. */
    public static void schedule(World world, int[] at, int state, boolean fluid, int delay, int priority) {
        update(world, SCHEDULE, new int[] {at[0], at[1], at[2], state, fluid ? 1 : 0, delay, priority, 0, 0, 0});
    }

    /** Tells whether a tick of a block or of its fluid waits. */
    public static boolean scheduled(World world, int[] at, int state, boolean fluid) {
        return LevelCalls.scheduled((MagnetiteWorld) world, at, state, fluid);
    }

    /** Runs an event of a block and tells the players near it. */
    public static void blockEvent(World world, int[] at, int state, int kind, int value) {
        update(world, BLOCK_EVENT, new int[] {at[0], at[1], at[2], state, kind, value, 0, 0, 0, 0});
    }

    /** Shows a level event to the players near it. */
    public static void levelEvent(World world, int event, int[] at, int data) {
        LevelCalls.levelEvent(((MagnetiteWorld) world).rustId(), event, at[0], at[1], at[2], data, NEAR, -1, "");
    }

    /** Emits a game event of an entity. */
    public static void gameEvent(World world, String key, double x, double y, double z, int source) {
        LevelCalls.gameEvent((MagnetiteWorld) world, key, x, y, z, source);
    }

    /** Sends a block to the players who see it. */
    public static void resend(World world, int x, int y, int z) {
        Location at = new Location(world, x, y, z);
        for (Player player : world.getPlayersSeeingChunk(x >> 4, z >> 4)) {
            player.sendBlockChange(at, world.getBlockData(at));
        }
    }

    /** Reads the block entity of a block. */
    public static @Nullable Tile tile(World world, int x, int y, int z) {
        HostCall.Result r = ((MagnetiteWorld) world).call(HostCall.BLOCK_ENTITY_GET,
                new Wire.Writer().i32(x).i32(y).i32(z).toBytes(), new int[] {x, y, z});
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return new Tile(x, y, z, in.text(), in.bytes());
    }

    /** Writes the data of a block entity. */
    public static void setTile(World world, Tile tile) {
        Map<String, Object> data = Nbt.decodeCompound(tile.data);
        TileTypes.settle(data);
        HostCall.call(HostCall.BLOCK_ENTITY_SET, ((MagnetiteWorld) world).rustId(), new Wire.Writer().i32(tile.x)
                .i32(tile.y).i32(tile.z).text(tile.kind).bytes(Nbt.encode(data)).toBytes());
    }

    /** Gives a block entity the data of a new one. */
    public static void clearTile(World world, Tile tile) {
        setTile(world, new Tile(tile.x, tile.y, tile.z, tile.kind, Nbt.encode(Map.of())));
    }

    /** Reads every block entity of a chunk. */
    public static List<Tile> tiles(World world, int chunkX, int chunkZ) {
        return WorldData.blockEntities((MagnetiteWorld) world, chunkX, chunkZ).stream()
                .map(t -> new Tile(t.x(), t.y(), t.z(), t.kind(), t.data())).toList();
    }
}
