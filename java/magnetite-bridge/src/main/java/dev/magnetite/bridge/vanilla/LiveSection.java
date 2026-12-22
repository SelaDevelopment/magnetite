package dev.magnetite.bridge.vanilla;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.lang.reflect.Field;
import net.minecraft.core.Holder;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerRO;

/** A chunk section whose blocks live in Rust. */
final class LiveSection extends LevelChunkSection {

    private static final VarHandle STATES = field("states", PalettedContainer.class);
    private static final VarHandle BIOMES = field("biomes", PalettedContainerRO.class);

    // Never runs.
    private LiveSection(PalettedContainer<BlockState> blocks, PalettedContainerRO<Holder<Biome>> biomes) {
        super(blocks, biomes);
        throw new IllegalStateException();
    }

    private static VarHandle field(String name, Class<?> type) {
        try {
            Field found = LevelChunkSection.class.getDeclaredField(name);
            found.setAccessible(true);
            return MethodHandles.privateLookupIn(LevelChunkSection.class, MethodHandles.lookup())
                    .unreflectVarHandle(found);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Minecraft sections have no " + name + " of " + type.getName(), e);
        }
    }

    static LevelChunkSection of(PalettedContainer<BlockState> blocks, PalettedContainer<Holder<Biome>> biomes) {
        LiveSection made = Players.allocate(LiveSection.class);
        setStates(made, blocks);
        setBiomes(made, biomes);
        return made;
    }

    /** Returns the blocks a section holds without reading them again. */
    @SuppressWarnings("unchecked")
    static PalettedContainer<BlockState> states(LevelChunkSection section) {
        return (PalettedContainer<BlockState>) STATES.getVolatile(section);
    }

    /** Returns the biomes a section holds without reading them again. */
    @SuppressWarnings("unchecked")
    static PalettedContainerRO<Holder<Biome>> biomes(LevelChunkSection section) {
        return (PalettedContainerRO<Holder<Biome>>) BIOMES.getVolatile(section);
    }

    /** Gives a section other blocks. */
    static void setStates(LevelChunkSection section, PalettedContainer<BlockState> blocks) {
        STATES.setVolatile(section, blocks);
    }

    /** Gives a section other biomes. */
    static void setBiomes(LevelChunkSection section, PalettedContainerRO<Holder<Biome>> biomes) {
        BIOMES.setVolatile(section, biomes);
    }
}
