package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.world.LevelAccess;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.util.Mth;
import net.minecraft.util.SimpleBitStorage;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.levelgen.Heightmap;
import org.jspecify.annotations.Nullable;

/** The heightmaps of a chunk read from Rust when a plugin asks. */
final class LiveHeights extends HashMap<Heightmap.Types, Heightmap> {

    private static final long serialVersionUID = 1L;
    private static final int COLUMNS = 256;

    /** The maps of a tick. */
    private record Maps(long tick, Map<Heightmap.Types, int[]> heights) {
    }

    private final transient LevelChunk chunk;
    private transient volatile @Nullable Maps maps;

    LiveHeights(LevelChunk chunk) {
        this.chunk = chunk;
    }

    // Off the Server thread the maps of one tick come together.
    private int[] heights(Heightmap.Types type) {
        Maps known = maps;
        if (known == null || known.tick != LiveTick.now() || ServerThread.isCurrent()) {
            known = ServerThread.ask(() -> new Maps(LiveTick.now(), read()));
            maps = known;
        }
        return known.heights.get(type);
    }

    private Map<Heightmap.Types, int[]> read() {
        Map<Heightmap.Types, int[]> out = new EnumMap<>(Heightmap.Types.class);
        int[][] found = LevelAccess.heights(((WorldLevel) chunk.getLevel()).getWorld(), chunk.getPos().x(),
                chunk.getPos().z());
        for (Heightmap.Types type : Heightmap.Types.values()) {
            out.put(type, found == null ? search(type) : found[switch (type) {
                case WORLD_SURFACE, WORLD_SURFACE_WG -> 0;
                case OCEAN_FLOOR, OCEAN_FLOOR_WG -> 1;
                case MOTION_BLOCKING -> 2;
                case MOTION_BLOCKING_NO_LEAVES -> 3;
            }]);
        }
        return out;
    }

    // Fresh writes hide the maps for a moment.
    private int[] search(Heightmap.Types type) {
        Level level = chunk.getLevel();
        BlockPos corner = chunk.getPos().getWorldPosition();
        int[] out = new int[COLUMNS];
        for (int i = 0; i < COLUMNS; i++) {
            out[i] = level.getHeight(type, corner.getX() + (i & 15), corner.getZ() + (i >> 4)) - level.getMinY();
        }
        return out;
    }

    @Override
    public @Nullable Heightmap get(Object key) {
        if (!(key instanceof Heightmap.Types type)) {
            return null;
        }
        Level level = chunk.getLevel();
        int[] heights = heights(type);
        Heightmap made = new Heightmap(chunk, type);
        made.setRawData(chunk, type,
                new SimpleBitStorage(Mth.ceillog2(level.getHeight() + 1), COLUMNS, heights).getRaw());
        return made;
    }

    @Override
    public boolean containsKey(Object key) {
        return key instanceof Heightmap.Types;
    }
}
