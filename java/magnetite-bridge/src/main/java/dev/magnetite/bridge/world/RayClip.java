package dev.magnetite.bridge.world;

import java.util.List;
import org.bukkit.block.BlockFace;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Finds where a ray enters the shape of a block. */
public final class RayClip {

    private static final double MARGIN = 1.0E-7;
    private static final BlockFace[] FACES = {
        BlockFace.DOWN, BlockFace.UP, BlockFace.NORTH, BlockFace.SOUTH, BlockFace.WEST, BlockFace.EAST
    };

    /** The part of the ray before the hit and the face it goes through. */
    public record Hit(double part, BlockFace face) {
    }

    private double best = 1;
    private @Nullable BlockFace face;

    private RayClip() {
    }

    /** Clips a ray against the boxes of a block at a position. */
    public static @Nullable Hit clip(List<BoundingBox> boxes, int x, int y, int z, Vector start, Vector ray) {
        if (boxes.isEmpty() || ray.lengthSquared() < MARGIN) {
            return null;
        }
        double[] from = {start.getX() - x, start.getY() - y, start.getZ() - z};
        double[] way = {ray.getX(), ray.getY(), ray.getZ()};
        RayClip clip = new RayClip();
        for (BoundingBox box : boxes) {
            double[] low = {box.getMinX(), box.getMinY(), box.getMinZ()};
            double[] high = {box.getMaxX(), box.getMaxY(), box.getMaxZ()};
            if (inside(from, way, low, high)) {
                return new Hit(0.001, against(way));
            }
            clip.axis(0, 1, 2, from, way, low, high, BlockFace.WEST, BlockFace.EAST);
            clip.axis(1, 2, 0, from, way, low, high, BlockFace.DOWN, BlockFace.UP);
            clip.axis(2, 0, 1, from, way, low, high, BlockFace.NORTH, BlockFace.SOUTH);
        }
        return clip.face == null ? null : new Hit(clip.best, clip.face);
    }

    // Tests the side of a box that faces the ray on one axis.
    private void axis(int a, int b, int c, double[] from, double[] way, double[] low, double[] high,
            BlockFace lowFace, BlockFace highFace) {
        if (Math.abs(way[a]) <= MARGIN) {
            return;
        }
        boolean up = way[a] > 0;
        double part = ((up ? low[a] : high[a]) - from[a]) / way[a];
        double pb = from[b] + part * way[b];
        double pc = from[c] + part * way[c];
        if (part > 0 && part < best && low[b] - MARGIN < pb && pb < high[b] + MARGIN
                && low[c] - MARGIN < pc && pc < high[c] + MARGIN) {
            best = part;
            face = up ? lowFace : highFace;
        }
    }

    // True when the ray starts inside the box.
    private static boolean inside(double[] from, double[] way, double[] low, double[] high) {
        for (int i = 0; i < 3; i++) {
            double at = from[i] + way[i] * 0.001;
            if (at < low[i] || at >= high[i]) {
                return false;
            }
        }
        return true;
    }

    // The face that looks at the start of the ray.
    private static BlockFace against(double[] way) {
        BlockFace nearest = BlockFace.NORTH;
        double most = Double.NEGATIVE_INFINITY;
        for (BlockFace f : FACES) {
            double dot = way[0] * f.getModX() + way[1] * f.getModY() + way[2] * f.getModZ();
            if (dot > most) {
                most = dot;
                nearest = f;
            }
        }
        return nearest.getOppositeFace();
    }
}
