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

/** Block and entity ray traces, like CraftWorld rayTrace. */
final class RayTracer {

    private static final BoundingBox CUBE = new BoundingBox(0, 0, 0, 1, 1, 1);
    // Shapes by state and mode that do not move with the block position.
    private static final Map<Long, List<BoundingBox>> SHAPES = new ConcurrentHashMap<>();

    private RayTracer() {
    }

    /** Traces blocks. */
    static @Nullable RayTraceResult blocks(MagnetiteWorld world, Vector start, Vector direction, double max,
            FluidCollisionMode fluids, boolean ignorePassable, @Nullable Predicate<? super Block> filter) {
        // Like CraftWorld, passable blocks drop out with the collision shapes.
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
            List<BoundingBox> boxes = boxes(data, state, fluids, mode, x, y, z);
            if (boxes.isEmpty()) {
                continue;
            }
            MagnetiteBlock block = new MagnetiteBlock(world, x, y, z);
            if (filter != null && !filter.test(block)) {
                continue;
            }
            RayTraceResult best = null;
            double bestDistance = Double.MAX_VALUE;
            for (BoundingBox box : boxes) {
                BoundingBox placed = box.clone().shift(x, y, z);
                RayTraceResult hit = placed.rayTrace(start, dir, max);
                if (hit != null) {
                    double d = hit.getHitPosition().distanceSquared(start);
                    if (d < bestDistance) {
                        bestDistance = d;
                        best = hit;
                    }
                }
            }
            if (best != null) {
                return new RayTraceResult(best.getHitPosition(), block, best.getHitBlockFace());
            }
        }
        return null;
    }

    // The boxes of the shape mode, with fluids as full cubes when the mode asks.
    private static List<BoundingBox> boxes(BlockData data, int state, FluidCollisionMode fluids, int mode, int x,
            int y, int z) {
        Material type = data.getMaterial();
        boolean fluid = type == Material.WATER || type == Material.LAVA
                || data instanceof Waterlogged w && w.isWaterlogged();
        if (fluid && fluids != FluidCollisionMode.NEVER) {
            boolean source = !(data instanceof Levelled l) || l.getLevel() == 0;
            if (fluids == FluidCollisionMode.ALWAYS || source) {
                return List.of(CUBE);
            }
        }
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

    // Voxels the ray crosses in order, like a 3D DDA walk.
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

    /** Returns the cardinal face a yaw looks toward, like vanilla Direction fromYRot. */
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
