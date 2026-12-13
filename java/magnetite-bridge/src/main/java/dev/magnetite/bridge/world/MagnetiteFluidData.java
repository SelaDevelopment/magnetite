package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.block.fluid.FluidData;
import org.bukkit.Fluid;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.Levelled;
import org.bukkit.block.data.Waterlogged;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** The fluid of a block like the Paper fluid data, with height and flow read from the world. */
public final class MagnetiteFluidData implements FluidData {

    // Kind of the block query that reads a fluid.
    private static final int Q_FLUID = 6;

    private final Fluid type;
    private final int level;
    private final boolean source;

    private MagnetiteFluidData(Fluid type, int level, boolean source) {
        this.type = type;
        this.level = level;
        this.source = source;
    }

    // The reply of a fluid query, type, amount, source, falling, height and flow.
    private record Read(String type, int amount, boolean source, double height, double[] flow) {
    }

    private static @Nullable Read read(MagnetiteWorld world, int x, int y, int z) {
        HostCall.Result r = world.call(HostCall.BLOCK_QUERY,
                new Wire.Writer().i32(Q_FLUID).i32(x).i32(y).i32(z).toBytes(), new int[] {x, y, z});
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String type = in.text();
        int amount = in.i32();
        boolean source = in.i32() != 0;
        in.i32();
        double height = Double.longBitsToDouble(in.i64());
        double[] flow = {Double.longBitsToDouble(in.i64()), Double.longBitsToDouble(in.i64()),
            Double.longBitsToDouble(in.i64())};
        return new Read(type, amount, source, height, flow);
    }

    private static Fluid fluid(String key) {
        // Flowing fluids have no type of their own since 26.4, so a flowing name means the fluid itself.
        NamespacedKey k = NamespacedKey.fromString(key.replace(":flowing_", ":"));
        Fluid f = k == null ? null : Registry.FLUID.get(k);
        return f != null ? f : Fluid.EMPTY;
    }

    /** Reads the fluid of a block of a world, empty when Rust cannot answer. */
    static FluidData of(MagnetiteWorld world, int x, int y, int z) {
        Read r = read(world, x, y, z);
        return r == null ? new MagnetiteFluidData(Fluid.EMPTY, 0, false)
                : new MagnetiteFluidData(fluid(r.type()), r.amount(), r.source());
    }

    /** Makes the fluid of block data that is not in a world, like a generator region holds. */
    public static FluidData of(BlockData data) {
        Material m = data.getMaterial();
        if (data instanceof Waterlogged w && w.isWaterlogged()
                || m == Material.BUBBLE_COLUMN) {
            return new MagnetiteFluidData(Fluid.WATER, 8, true);
        }
        if ((m == Material.WATER || m == Material.LAVA)
                && data instanceof Levelled l) {
            boolean water = m == Material.WATER;
            int legacy = l.getLevel();
            if (legacy == 0) {
                return new MagnetiteFluidData(water ? Fluid.WATER : Fluid.LAVA, 8, true);
            }
            // Falling fluid is full, others lose one per level like the legacy level.
            int amount = legacy >= 8 ? 8 : 8 - legacy;
            return new MagnetiteFluidData(water ? Fluid.WATER : Fluid.LAVA, amount, false);
        }
        return new MagnetiteFluidData(Fluid.EMPTY, 0, false);
    }

    @Override
    public Fluid getFluidType() {
        return type;
    }

    @Override
    public FluidData clone() {
        return new MagnetiteFluidData(type, level, source);
    }

    @Override
    public Vector computeFlowDirection(Location location) {
        if (!(location.getWorld() instanceof MagnetiteWorld world)) {
            return new Vector();
        }
        Read r = read(world, location.getBlockX(), location.getBlockY(), location.getBlockZ());
        return r == null ? new Vector() : new Vector(r.flow()[0], r.flow()[1], r.flow()[2]);
    }

    @Override
    public int getLevel() {
        return level;
    }

    @Override
    public float computeHeight(Location location) {
        if (!(location.getWorld() instanceof MagnetiteWorld world)) {
            return level / 9.0f;
        }
        Read r = read(world, location.getBlockX(), location.getBlockY(), location.getBlockZ());
        return r == null ? level / 9.0f : (float) r.height();
    }

    @Override
    public boolean isSource() {
        return source;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetiteFluidData o && o.type == type && o.level == level && o.source == source;
    }

    @Override
    public int hashCode() {
        return type.hashCode() * 31 + level * 2 + (source ? 1 : 0);
    }

    @Override
    public String toString() {
        return "FluidData{" + type + ", level=" + level + ", source=" + source + "}";
    }
}
