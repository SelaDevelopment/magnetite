package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.world.LevelAccess;
import dev.magnetite.bridge.world.StateBlockData;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import org.bukkit.Material;
import org.bukkit.block.data.BlockData;
import org.bukkit.craftbukkit.block.data.CraftBlockData;
import org.bukkit.craftbukkit.util.CraftMagicNumbers;

/** Converts blocks between Bukkit and Minecraft. */
public final class Blocks {

    private Blocks() {
    }

    /** Returns the Minecraft state of block data. */
    public static BlockState state(BlockData data) {
        return Block.stateById(StateBlockData.stateOf(data));
    }

    /** Makes the block data of a Minecraft state. */
    public static CraftBlockData data(BlockState state) {
        if (StateBlockData.ofState(Block.getId(state)) instanceof CraftBlockData data) {
            return data;
        }
        throw new IllegalArgumentException("Magnetite does not know " + state);
    }

    /** Returns the material of a Minecraft state. */
    public static Material material(BlockState state) {
        return data(state).getMaterial();
    }

    /** Lets Rust tell a block of a change next to it. False when the level is none of the server. */
    public static boolean tellsRust(Level level, BlockPos pos, Block changed) {
        if (level instanceof WorldLevel live) {
            LevelAccess.tellQuietly(live.getWorld(), pos.getX(), pos.getY(), pos.getZ(),
                    Block.getId(changed.defaultBlockState()));
            return true;
        }
        return false;
    }

    /** Returns the block of a material. */
    public static Block block(Material material) {
        return Keys.find(BuiltInRegistries.BLOCK, CraftMagicNumbers.INSTANCE.fromLegacy(material).getKey());
    }

    /** Returns the state of a material with an old data value. */
    public static BlockState state(Material material, byte data) {
        return data == 0 ? block(material).defaultBlockState()
                : state(CraftMagicNumbers.INSTANCE.fromLegacy(CraftMagicNumbers.INSTANCE.toLegacy(material), data));
    }
}
