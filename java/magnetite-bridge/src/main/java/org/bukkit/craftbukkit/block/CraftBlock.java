package org.bukkit.craftbukkit.block;

import dev.magnetite.bridge.base.AbstractBlock;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.state.BlockState;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.block.data.CraftBlockData;

/** A block under its CraftBukkit name. */
public abstract class CraftBlock extends AbstractBlock {

    /** Returns the block at a position of a level. */
    public static CraftBlock at(LevelAccessor level, BlockPos pos) {
        for (World world : Bukkit.getWorlds()) {
            if (world instanceof CraftWorld craft && craft.getHandle() == level) {
                return (CraftBlock) world.getBlockAt(pos.getX(), pos.getY(), pos.getZ());
            }
        }
        throw new IllegalArgumentException("The level belongs to no world of this server");
    }

    /** Returns the position. */
    public BlockPos getPosition() {
        return new BlockPos(getX(), getY(), getZ());
    }

    /** Returns the Minecraft block state. */
    public BlockState getNMS() {
        return ((CraftBlockData) getBlockData()).getState();
    }
}
