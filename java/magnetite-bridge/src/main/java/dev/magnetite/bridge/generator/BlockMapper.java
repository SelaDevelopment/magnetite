package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.world.StateBlockData;
import org.bukkit.HeightMap;
import org.bukkit.Material;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** Maps Bukkit blocks to the network state ids Rust stores. Tests use their own mapping. */
interface BlockMapper {

    /** The mapping of the running server. */
    BlockMapper GAME = new BlockMapper() {
        @Override
        public int state(Material material) {
            return GameData.get().defaultState(material);
        }

        @Override
        public int state(BlockData data) {
            return StateBlockData.stateOf(data);
        }

        @Override
        public Material material(int state) {
            return GameData.get().blockMaterial(state);
        }

        @Override
        public BlockData data(int state) {
            BlockData data = StateBlockData.ofState(state);
            return data != null ? data : StateBlockData.ofMaterial(Material.AIR);
        }

        @Override
        public boolean solid(int state) {
            GameData game = GameData.get();
            int index = game.blockIndexOfState(state);
            return index >= 0 && (game.blockFact(index, 3) & 1) != 0;
        }

        @Override
        public @Nullable String tileKind(int state) {
            return TileKinds.of(material(state));
        }
    };

    /** Returns the default state of a block material, minus one for a non block. */
    int state(Material material);

    /** Returns the state of block data. */
    int state(BlockData data);

    /** Returns the material of a state, AIR when unknown. */
    Material material(int state);

    /** Returns the block data of a state. */
    BlockData data(int state);

    /** Tells whether a state blocks motion, for the ocean floor heightmap. */
    boolean solid(int state);

    /** Returns the block entity type of a state, null for blocks without one. */
    @Nullable String tileKind(int state);

    /** Tells whether a state counts for a heightmap. */
    default boolean counts(HeightMap map, int state) {
        Material m = material(state);
        return switch (map) {
            case WORLD_SURFACE, WORLD_SURFACE_WG -> !m.isAir();
            case OCEAN_FLOOR, OCEAN_FLOOR_WG -> solid(state);
            case MOTION_BLOCKING -> solid(state) || m == Material.WATER || m == Material.LAVA;
            case MOTION_BLOCKING_NO_LEAVES -> (solid(state) || m == Material.WATER || m == Material.LAVA)
                    && !m.name().endsWith("_LEAVES");
        };
    }
}
