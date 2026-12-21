package dev.magnetite.bridge.world;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Predicate;
import org.bukkit.FluidCollisionMode;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.Levelled;
import org.bukkit.block.data.Waterlogged;
import org.bukkit.entity.Entity;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Block and entity ray traces. */
final class RayTracer {

    // Shapes by state and mode that do not move with the block position.
    private static final Map<Long, List<BoundingBox>> SHAPES = new ConcurrentHashMap<>();

    private RayTracer() {
    }

    /** Traces blocks. */
    static @Nullable RayTraceResult blocks(MagnetiteWorld world, Vector start, Vector direction, double max,
            FluidCollisionMode fluids, boolean ignorePassable, @Nullable Predicate<? super Block> filter) {
        // Passable blocks drop out with the collision shapes.
        return blocks(world, start, direction, max, fluids, ignorePassable ? WorldQueries.COLLIDER : WorldQueries.OUTLINE,
                filter);
    }

    /** Traces blocks with the shapes of a block collision mode. */
    static @Nullable RayTraceResult blocks(MagnetiteWorld world, Vector start, Vector direction, double max,
            FluidCollisionMode fluids, int mode, @Nullable Predicate<? super Block> filter) {
        if (max <= 0 || direction.lengthSquared() == 0) {
            return null;
        }
        Vector dir = direction.clone().normalize();
        Vector ray = dir.clone().multiply(max);
        int[] cells = cells(start, dir, max);
        int[] states = world.blockStates(cells);
        for (int i = 0; i < states.length; i++) {
            int state = states[i];
            int x = cells[i * 3];
            int y = cells[i * 3 + 1];
            int z = cells[i * 3 + 2];
            if (state < 0) {
                continue;
            }
            BlockData data = StateBlockData.ofState(state);
            if (data == null || data.getMaterial().isAir()) {
                continue;
            }
            List<BoundingBox> boxes = boxes(data, state, mode, x, y, z);
            List<BoundingBox> fluid = fluid(world, data, fluids, x, y, z);
            if (boxes.isEmpty() && fluid.isEmpty()) {
                continue;
            }
            MagnetiteBlock block = new MagnetiteBlock(world, x, y, z);
            if (filter != null && !filter.test(block)) {
                continue;
            }
            RayClip.Hit hit = RayClip.clip(boxes, x, y, z, start, ray);
            RayClip.Hit wet = RayClip.clip(fluid, x, y, z, start, ray);
            if (hit == null || wet != null && wet.part() < hit.part()) {
                hit = wet;
            }
            if (hit != null) {
                Vector at = start.clone().add(ray.clone().multiply(hit.part()));
                return new RayTraceResult(at, block, hit.face());
            }
        }
        return null;
    }

    // The fluid a block holds or air.
    private static Material fluidOf(@Nullable BlockData data) {
        if (data == null) {
            return Material.AIR;
        }
        Material type = data.getMaterial();
        return switch (type) {
            case WATER, LAVA -> type;
            case BUBBLE_COLUMN, KELP, KELP_PLANT, SEAGRASS, TALL_SEAGRASS -> Material.WATER;
            default -> data instanceof Waterlogged w && w.isWaterlogged() ? Material.WATER : Material.AIR;
        };
    }

    // The box of the fluid in a block.
    private static List<BoundingBox> fluid(MagnetiteWorld world, BlockData data, FluidCollisionMode fluids, int x,
            int y, int z) {
        Material fluid = fluids == FluidCollisionMode.NEVER ? Material.AIR : fluidOf(data);
        if (fluid == Material.AIR) {
            return List.of();
        }
        int level = data.getMaterial() == fluid && data instanceof Levelled l ? l.getLevel() : 0;
        if (level != 0 && fluids == FluidCollisionMode.SOURCE_ONLY) {
            return List.of();
        }
        int above = world.blockStates(new int[] {x, y + 1, z})[0];
        boolean full = above >= 0 && fluidOf(StateBlockData.ofState(above)) == fluid;
        int amount = level >= 8 ? 8 : 8 - level;
        return List.of(new BoundingBox(0, 0, 0, 1, full ? 1 : amount / 9.0f, 1));
    }

    // The boxes of the shape mode.
    private static List<BoundingBox> boxes(BlockData data, int state, int mode, int x, int y, int z) {
        Material type = data.getMaterial();
        if (type == Material.WATER || type == Material.LAVA) {
            return List.of();
        }
        long key = (long) state << 2 | mode;
        List<BoundingBox> cached = SHAPES.get(key);
        if (cached != null) {
            return cached;
        }
        WorldQueries.Shape shape = WorldQueries.shape(state, mode, x, y, z);
        if (!shape.moves()) {
            SHAPES.put(key, shape.boxes());
        }
        return shape.boxes();
    }

    // Voxels the ray crosses in order.
    private static int[] cells(Vector start, Vector dir, double max) {
        List<int[]> out = new ArrayList<>();
        int x = (int) Math.floor(start.getX());
        int y = (int) Math.floor(start.getY());
        int z = (int) Math.floor(start.getZ());
        int stepX = (int) Math.signum(dir.getX());
        int stepY = (int) Math.signum(dir.getY());
        int stepZ = (int) Math.signum(dir.getZ());
        double tx = boundary(start.getX(), dir.getX(), x);
        double ty = boundary(start.getY(), dir.getY(), y);
        double tz = boundary(start.getZ(), dir.getZ(), z);
        double dx = stepX == 0 ? Double.MAX_VALUE : Math.abs(1 / dir.getX());
        double dy = stepY == 0 ? Double.MAX_VALUE : Math.abs(1 / dir.getY());
        double dz = stepZ == 0 ? Double.MAX_VALUE : Math.abs(1 / dir.getZ());
        double t = 0;
        while (t <= max && out.size() < 4096) {
            out.add(new int[] {x, y, z});
            if (tx < ty && tx < tz) {
                t = tx;
                tx += dx;
                x += stepX;
            } else if (ty < tz) {
                t = ty;
                ty += dy;
                y += stepY;
            } else {
                t = tz;
                tz += dz;
                z += stepZ;
            }
        }
        int[] flat = new int[out.size() * 3];
        for (int i = 0; i < out.size(); i++) {
            System.arraycopy(out.get(i), 0, flat, i * 3, 3);
        }
        return flat;
    }

    private static double boundary(double start, double dir, int cell) {
        if (dir > 0) {
            return (cell + 1 - start) / dir;
        }
        if (dir < 0) {
            return (cell - start) / dir;
        }
        return Double.MAX_VALUE;
    }

    /** Traces entities by their bounding boxes grown by a margin. */
    static @Nullable RayTraceResult entities(Collection<? extends Entity> candidates, Vector start, Vector direction,
            double max, double raySize, @Nullable Predicate<? super Entity> filter) {
        if (max <= 0 || direction.lengthSquared() == 0) {
            return null;
        }
        Vector dir = direction.clone().normalize();
        RayTraceResult best = null;
        double bestDistance = Double.MAX_VALUE;
        Entity hitEntity = null;
        for (Entity e : candidates) {
            if (filter != null && !filter.test(e)) {
                continue;
            }
            RayTraceResult hit = e.getBoundingBox().expand(raySize).rayTrace(start, dir, max);
            if (hit != null) {
                double d = hit.getHitPosition().distanceSquared(start);
                if (d < bestDistance) {
                    bestDistance = d;
                    best = hit;
                    hitEntity = e;
                }
            }
        }
        return best == null ? null : new RayTraceResult(best.getHitPosition(), hitEntity, best.getHitBlockFace());
    }

    /** Picks the nearer of a block and an entity hit. */
    static @Nullable RayTraceResult nearest(Vector start, @Nullable RayTraceResult block,
            @Nullable RayTraceResult entity) {
        if (block == null) {
            return entity;
        }
        if (entity == null) {
            return block;
        }
        return block.getHitPosition().distanceSquared(start) <= entity.getHitPosition().distanceSquared(start)
                ? block : entity;
    }

    /** Returns the cardinal face a yaw looks toward. */
    static BlockFace facing(float yaw) {
        int i = (int) Math.floor(yaw / 90.0 + 0.5) & 3;
        return switch (i) {
            case 0 -> BlockFace.SOUTH;
            case 1 -> BlockFace.WEST;
            case 2 -> BlockFace.NORTH;
            default -> BlockFace.EAST;
        };
    }
}
