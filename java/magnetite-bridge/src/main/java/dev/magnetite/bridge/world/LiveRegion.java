package dev.magnetite.bridge.world;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Location;
import org.bukkit.block.BlockState;
import org.bukkit.generator.LimitedRegion;
import org.jspecify.annotations.Nullable;

/** A limited region over a live world around one chunk, like Paper gives structure transformers. */
final class LiveRegion implements InvocationHandler {

    /** Blocks around the center chunk the region reaches, like CraftLimitedRegion. */
    private static final int BUFFER = 16;

    private final MagnetiteWorld world;
    private final int chunkX;
    private final int chunkZ;

    private LiveRegion(MagnetiteWorld world, int chunkX, int chunkZ) {
        this.world = world;
        this.chunkX = chunkX;
        this.chunkZ = chunkZ;
    }

    /** Makes the region around a chunk. */
    static LimitedRegion around(MagnetiteWorld world, int chunkX, int chunkZ) {
        return (LimitedRegion) Proxy.newProxyInstance(LimitedRegion.class.getClassLoader(),
                new Class<?>[] {LimitedRegion.class}, new LiveRegion(world, chunkX, chunkZ));
    }

    private boolean inside(int x, int y, int z) {
        int x0 = (chunkX << 4) - BUFFER;
        int z0 = (chunkZ << 4) - BUFFER;
        return x >= x0 && x < x0 + 16 + 2 * BUFFER && z >= z0 && z < z0 + 16 + 2 * BUFFER
                && y >= world.getMinHeight() && y < world.getMaxHeight();
    }

    private List<BlockState> tiles() {
        List<BlockState> out = new ArrayList<>();
        for (int dx = -1; dx <= 1; dx++) {
            for (int dz = -1; dz <= 1; dz++) {
                for (BlockState s : world.getChunkAt(chunkX + dx, chunkZ + dz).getTileEntities()) {
                    out.add(s);
                }
            }
        }
        return out;
    }

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        if (method.isDefault()) {
            return InvocationHandler.invokeDefault(self, method, a);
        }
        switch (method.getName()) {
            case "getBuffer" -> {
                return BUFFER;
            }
            case "isInRegion" -> {
                if (a.length == 1) {
                    Location l = (Location) a[0];
                    return inside(l.getBlockX(), l.getBlockY(), l.getBlockZ());
                }
                return inside((Integer) a[0], (Integer) a[1], (Integer) a[2]);
            }
            case "getTileEntities" -> {
                return tiles();
            }
            case "setBlockState" -> {
                BlockState state = (BlockState) a[3];
                state.copy(new Location(world, (Integer) a[0], (Integer) a[1], (Integer) a[2])).update(true, false);
                return null;
            }
            case "scheduleBlockUpdate" -> {
                world.getBlockAt((Integer) a[0], (Integer) a[1], (Integer) a[2]).tick();
                return null;
            }
            case "scheduleFluidUpdate" -> {
                world.getBlockAt((Integer) a[0], (Integer) a[1], (Integer) a[2]).fluidTick();
                return null;
            }
            case "getWorld" -> {
                return world;
            }
            case "getCenterChunkX" -> {
                return chunkX;
            }
            case "getCenterChunkZ" -> {
                return chunkZ;
            }
            case "hashCode" -> {
                return System.identityHashCode(self);
            }
            case "equals" -> {
                return self == a[0];
            }
            case "toString" -> {
                return "LiveRegion{" + world.getName() + " " + chunkX + "," + chunkZ + "}";
            }
            default -> {
                try {
                    return world.getClass().getMethod(method.getName(), method.getParameterTypes()).invoke(world, a);
                } catch (InvocationTargetException e) {
                    throw e.getCause();
                }
            }
        }
    }
}
