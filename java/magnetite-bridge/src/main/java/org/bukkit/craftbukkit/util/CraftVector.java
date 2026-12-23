// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.util;

import net.minecraft.core.BlockPos;
import net.minecraft.world.phys.Vec3;
import org.bukkit.util.Vector;

/** Vector conversions under their CraftBukkit name. */
public final class CraftVector {

    private CraftVector() {
    }

    /** Returns the Bukkit vector of a Minecraft one. */
    public static Vector toBukkit(Vec3 minecraft) {
        return new Vector(minecraft.x, minecraft.y, minecraft.z);
    }

    /** Returns the Bukkit vector of a block position. */
    public static Vector toBukkit(BlockPos minecraft) {
        return new Vector(minecraft.getX(), minecraft.getY(), minecraft.getZ());
    }

    /** Returns the Minecraft vector of a Bukkit one. */
    public static Vec3 toVec3(Vector bukkit) {
        return new Vec3(bukkit.getX(), bukkit.getY(), bukkit.getZ());
    }

    /** Returns the block position of a vector. */
    public static BlockPos toBlockPos(Vector bukkit) {
        return BlockPos.containing(bukkit.getX(), bukkit.getY(), bukkit.getZ());
    }
}
