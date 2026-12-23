package org.bukkit.craftbukkit.block;

import dev.magnetite.bridge.base.AbstractBlock;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.state.BlockState;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.block.BlockFace;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.block.data.CraftBlockData;
import org.jspecify.annotations.Nullable;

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

    /** Returns the Minecraft block state. */
    public BlockState getBlockState() {
        return getNMS();
    }

    /** Returns the world. */
    public CraftWorld getCraftWorld() {
        return (CraftWorld) getWorld();
    }

    /** Returns the Minecraft level. */
    public LevelAccessor getLevel() {
        return getCraftWorld().getHandle();
    }

    /** Returns the Bukkit face of a direction. */
    public static BlockFace notchToBlockFace(@Nullable Direction direction) {
        return direction == null ? BlockFace.SELF : BlockFace.valueOf(direction.name());
    }

    /** Returns the direction of a Bukkit face. */
    public static @Nullable Direction blockFaceToNotch(@Nullable BlockFace face) {
        return face == null || !face.isCartesian() ? null : Direction.valueOf(face.name());
    }
}
