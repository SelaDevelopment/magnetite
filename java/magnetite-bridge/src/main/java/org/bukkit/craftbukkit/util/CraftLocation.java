// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.util;

import net.minecraft.core.BlockPos;
import net.minecraft.core.GlobalPos;
import net.minecraft.core.Vec3i;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.craftbukkit.CraftWorld;
import org.jspecify.annotations.Nullable;

/** Location conversions under their CraftBukkit name. */
public final class CraftLocation {

    private CraftLocation() {
    }

    private static @Nullable World world(@Nullable Level level) {
        return level == null ? null : CraftWorld.of(level);
    }

    /** Returns the location of a position without a world. */
    public static Location toBukkit(Vec3 at) {
        return toBukkit(at, (World) null);
    }

    /** Returns the location of a position in a world. */
    public static Location toBukkit(Vec3 at, @Nullable World world) {
        return toBukkit(at, world, 0, 0);
    }

    /** Returns the location of a position and a direction in a world. */
    public static Location toBukkit(Vec3 at, @Nullable World world, float yaw, float pitch) {
        return new Location(world, at.x, at.y, at.z, yaw, pitch);
    }

    /** Returns the location of a position in a level. */
    public static Location toBukkit(Vec3 at, @Nullable Level level) {
        return toBukkit(at, world(level));
    }

    /** Returns the location of a position and a direction in a level. */
    public static Location toBukkit(Vec3 at, @Nullable Level level, float yaw, float pitch) {
        return toBukkit(at, world(level), yaw, pitch);
    }

    /** Returns the location of a block without a world. */
    public static Location toBukkit(Vec3i at) {
        return toBukkit(at, (World) null);
    }

    /** Returns the location of a block in a world. */
    public static Location toBukkit(Vec3i at, @Nullable World world) {
        return toBukkit(at, world, 0, 0);
    }

    /** Returns the location of a block with a direction in a world. */
    public static Location toBukkit(Vec3i at, @Nullable World world, float yaw, float pitch) {
        return new Location(world, at.getX(), at.getY(), at.getZ(), yaw, pitch);
    }

    /** Returns the location of a block in a level. */
    public static Location toBukkit(Vec3i at, @Nullable Level level) {
        return toBukkit(at, world(level));
    }

    /** Returns the location of a block with a direction in a level. */
    public static Location toBukkit(Vec3i at, @Nullable Level level, float yaw, float pitch) {
        return toBukkit(at, world(level), yaw, pitch);
    }

    /** Returns the block position of a location. */
    public static BlockPos toBlockPos(Location at) {
        return new BlockPos(at.getBlockX(), at.getBlockY(), at.getBlockZ());
    }

    /** Returns the block position of a location with its dimension. */
    public static GlobalPos toGlobalPos(Location at) {
        return GlobalPos.of(((CraftWorld) at.getWorld()).getHandle().dimension(), toBlockPos(at));
    }

    /** Returns the location of a block position with its dimension. */
    public static Location fromGlobalPos(GlobalPos at) {
        return toBukkit(at.pos(), MinecraftServer.getServer().getLevel(at.dimension()));
    }

    /** Returns the position of a location. */
    public static Vec3 toVec3(Location at) {
        return new Vec3(at.getX(), at.getY(), at.getZ());
    }
}
