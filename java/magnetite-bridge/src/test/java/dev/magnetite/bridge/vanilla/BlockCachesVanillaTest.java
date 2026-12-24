package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;
import java.util.stream.Stream;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.VoxelShape;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

@Tag("vanilla")
class BlockCachesVanillaTest {

    @Test
    void blockStatesFillTheirCacheWhenSeveralThreadsAsk() {
        List<BlockState> states = new ArrayList<>();
        Block.BLOCK_STATE_REGISTRY.forEach(states::add);
        assertTrue(states.stream().anyMatch(state -> ((BlockCaches.Lazy) state).cacheStep() != 0));
        long wrong = Stream.of(1, 2, 3, 4).parallel().flatMap(i -> states.stream()).filter(state -> {
            VoxelShape shape = state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            return state.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)
                    != Block.isShapeFullBlock(shape) || state.getFluidState() == null
                    || state.isSolidRender() && state.getLightDampening() == 0 && state.canOcclude()
                    || ((BlockCaches.Lazy) state).cacheStep() != 0;
        }).count();
        assertEquals(0, wrong);
        assertTrue(Blocks.WATER.defaultBlockState().getFluidState().isSource());
        assertEquals(15, Blocks.STONE.defaultBlockState().getLightDampening());
    }
}
