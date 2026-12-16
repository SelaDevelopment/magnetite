package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.bukkit.Location;
import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** The saved respawn point of a player. */
record RespawnSpot(Location block, boolean forced) {

    private static final int FIND = 22;

    /** Reads a respawn point after its world. */
    static RespawnSpot read(Wire.Reader in, @Nullable World world) {
        int x = in.i32();
        int y = in.i32();
        int z = in.i32();
        float yaw = (float) Double.longBitsToDouble(in.i64());
        float pitch = (float) Double.longBitsToDouble(in.i64());
        return new RespawnSpot(new Location(world, x, y, z, yaw, pitch), in.i32() != 0);
    }

    /** Where the player would appear now. Null when the bed or anchor no longer works. */
    @Nullable Location find() {
        World world = block.getWorld();
        Wire.Writer w = new Wire.Writer().i32(FIND).text(world.getKey().toString()).i32(block.getBlockX())
                .i32(block.getBlockY()).i32(block.getBlockZ()).i64(Double.doubleToLongBits(block.getYaw()))
                .i64(Double.doubleToLongBits(block.getPitch())).i32(forced ? 1 : 0);
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, w.toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        double x = Double.longBitsToDouble(in.i64());
        double y = Double.longBitsToDouble(in.i64());
        double z = Double.longBitsToDouble(in.i64());
        float yaw = (float) Double.longBitsToDouble(in.i64());
        return new Location(world, x, y, z, yaw, (float) Double.longBitsToDouble(in.i64()));
    }

    /** The saved block or the place where the player would appear now. */
    @Nullable Location at(boolean validate) {
        return validate ? find() : block;
    }
}
