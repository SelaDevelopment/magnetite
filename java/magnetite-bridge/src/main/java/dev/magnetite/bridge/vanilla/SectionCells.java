package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.world.LevelAccess;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainer;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** The values of one chunk section. */
final class SectionCells {

    private static final int BLOCK_AGE = 5;
    private static final int BIOME_AGE = 40;
    private static final int COUNT = LiveContainer.SIDE * LiveContainer.SIDE * LiveContainer.SIDE;

    private SectionCells() {
    }

    private static int[] positions(BlockPos corner) {
        return positions(corner, 1);
    }

    /** Lists every block of sections above each other with x first and y last. */
    static int[] positions(BlockPos corner, int sections) {
        int count = COUNT * sections;
        int[] at = new int[count * 3];
        for (int i = 0; i < count; i++) {
            at[i * 3] = corner.getX() + (i & 15);
            at[i * 3 + 1] = corner.getY() + (i >> 8);
            at[i * 3 + 2] = corner.getZ() + (i >> 4 & 15);
        }
        return at;
    }

    /** Returns the name of a biome. */
    static NamespacedKey key(Holder<Biome> biome) {
        Identifier id = biome.unwrapKey().orElseThrow().identifier();
        return new NamespacedKey(id.getNamespace(), id.getPath());
    }

    /** The block states from a corner on. */
    record States(WorldLevel level, BlockPos corner, @Nullable Runnable along)
            implements LiveContainer.Cells<BlockState> {

        @Override
        public void readAlong() {
            if (along != null) {
                along.run();
            }
        }

        @Override
        public BlockState get(int x, int y, int z) {
            return level.getBlockState(corner.offset(x, y, z));
        }

        @Override
        public void set(int x, int y, int z, BlockState state) {
            level.setAlone(corner.offset(x, y, z), state);
        }

        @Override
        public List<BlockState> all() {
            List<BlockState> out = new ArrayList<>(COUNT);
            for (int state : LevelAccess.states(level.getWorld(), positions(corner))) {
                out.add(Block.stateById(state));
            }
            return out;
        }

        @Override
        public PalettedContainer<BlockState> make() {
            return level.palettedContainerFactory().createForBlockStates();
        }

        @Override
        public int age() {
            return BLOCK_AGE;
        }
    }

    /** The biomes from a corner on. */
    record Biomes(WorldLevel level, BlockPos corner) implements LiveContainer.Cells<Holder<Biome>> {

        @Override
        public Holder<Biome> get(int x, int y, int z) {
            return level.getBiome(corner.offset(x, y, z));
        }

        @Override
        public void set(int x, int y, int z, Holder<Biome> biome) {
            level.setBiome(corner.offset(x, y, z), biome);
        }

        @Override
        public List<Holder<Biome>> all() {
            Registry<Biome> registry = level.registryAccess().lookupOrThrow(Registries.BIOME);
            Map<NamespacedKey, Holder<Biome>> known = new HashMap<>();
            List<Holder<Biome>> out = new ArrayList<>(COUNT);
            for (NamespacedKey key : LevelAccess.biomes(level.getWorld(), positions(corner))) {
                out.add(known.computeIfAbsent(key, k -> registry.getOrThrow(ResourceKey.create(Registries.BIOME,
                        Identifier.fromNamespaceAndPath(k.getNamespace(), k.getKey())))));
            }
            return out;
        }

        @Override
        public PalettedContainer<Holder<Biome>> make() {
            return level.palettedContainerFactory().createForBiomes();
        }

        @Override
        public int age() {
            return BIOME_AGE;
        }
    }
}
