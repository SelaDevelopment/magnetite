package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.nbt.Nbt;
import java.util.Map;
import org.bukkit.block.BlockState;
import org.bukkit.entity.Entity;
import org.bukkit.generator.LimitedRegion;
import org.bukkit.RegionAccessor;
import org.jspecify.annotations.Nullable;

/** Lets a structure placement write into the limited region of a block populator. */
public final class RegionPlacer {

    private RegionPlacer() {
    }

    /** Tells whether a region accessor is the limited region of a block populator. */
    public static boolean isRegion(RegionAccessor accessor) {
        return accessor instanceof GenLimitedRegion;
    }

    /** Makes a block state of the region that is not written yet. */
    public static BlockState state(LimitedRegion region, int x, int y, int z, int state, @Nullable String kind,
            byte @Nullable [] nbt) {
        GenLimitedRegion r = (GenLimitedRegion) region;
        RegionStore.Tile tile = null;
        if (kind != null) {
            Map<String, Object> data = nbt == null ? Nbt.compound() : Nbt.decodeCompound(nbt);
            for (String k : new String[] {"id", "x", "y", "z"}) {
                data.remove(k);
            }
            tile = new RegionStore.Tile(kind, data, null);
        }
        return GenBlockState.of(r, x, y, z, state, tile);
    }

    /** Wraps saved entity data as an entity of the region that is not added yet. */
    public static @Nullable Entity entity(LimitedRegion region, Map<String, Object> data) {
        return GenEntity.of((GenLimitedRegion) region, new RegionStore.Saved(data));
    }
}
