package dev.magnetite.bridge.vanilla;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import org.bukkit.block.Block;
import org.bukkit.craftbukkit.block.CraftBlockState;
import org.jspecify.annotations.Nullable;

/** The blocks a level keeps for a plugin while a tree or feature grows. */
public final class Captures {

    /** The fields the level class gets. */
    private static final class Fields {

        static final VarHandle KEEPS = field("captureBlockStates", boolean.class);
        static final VarHandle GROWS = field("captureTreeGeneration", boolean.class);
        static final VarHandle BLOCKS = field("capturedBlockStates", Map.class);
        static final VarHandle ENTITIES = field("capturedBlockEntities", Map.class);

        private static VarHandle field(String name, Class<?> type) {
            try {
                return MethodHandles.publicLookup().findVarHandle(Level.class, name, type);
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    private Captures() {
    }

    /** Gives a level its empty lists. */
    static void prepare(Level level) {
        Fields.BLOCKS.set(level, new LinkedHashMap<BlockPos, CraftBlockState>());
        Fields.ENTITIES.set(level, new HashMap<BlockPos, BlockEntity>());
    }

    @SuppressWarnings("unchecked")
    private static Map<BlockPos, CraftBlockState> blocks(Level level) {
        return (Map<BlockPos, CraftBlockState>) Fields.BLOCKS.get(level);
    }

    @SuppressWarnings("unchecked")
    private static Map<BlockPos, BlockEntity> entities(Level level) {
        return (Map<BlockPos, BlockEntity>) Fields.ENTITIES.get(level);
    }

    /** Tells whether new blocks stay out of the world. */
    static boolean grows(Level level) {
        return (boolean) Fields.GROWS.get(level);
    }

    /** Returns the kept state of a block. */
    static @Nullable BlockState state(Level level, BlockPos pos) {
        CraftBlockState found = grows(level) ? blocks(level).get(pos) : null;
        return found == null ? null : found.getHandle();
    }

    /** Returns the block entity of a kept block. */
    static @Nullable BlockEntity entity(Level level, BlockPos pos) {
        return entities(level).get(pos);
    }

    /** Keeps a new block instead of the world. */
    static void keep(ServerLevel level, BlockPos pos, BlockState state, int flags) {
        if (blocks(level).isEmpty()) {
            entities(level).clear();
        }
        BlockPos at = pos.immutable();
        blocks(level).put(at, snapshot(level, at, state, flags));
        BlockEntity made = entity(level, at, state);
        if (made == null) {
            entities(level).remove(at);
        } else {
            entities(level).put(at, made);
        }
    }

    /** Keeps what a block was before its first change. */
    static void before(ServerLevel level, BlockPos pos, BlockState old, int flags) {
        if ((boolean) Fields.KEEPS.get(level)) {
            blocks(level).computeIfAbsent(pos.immutable(), at -> snapshot(level, at, old, flags));
        }
    }

    /** Makes a snapshot of a block with another state. */
    public static CraftBlockState snapshot(ServerLevel level, BlockPos pos, BlockState state, int flags) {
        Block block = ((WorldLevel) level).getWorld().getBlockAt(pos.getX(), pos.getY(), pos.getZ());
        org.bukkit.block.BlockState shown = block.getState();
        shown.setBlockData(Blocks.data(state));
        return new CraftBlockState(shown, flags);
    }

    /** Makes the block entity of a state. */
    public static @Nullable BlockEntity entity(ServerLevel level, BlockPos pos, BlockState state) {
        if (!(state.getBlock() instanceof EntityBlock block)) {
            return null;
        }
        BlockEntity made = block.newBlockEntity(pos, state);
        if (made != null) {
            made.setLevel(level);
        }
        return made;
    }
}
