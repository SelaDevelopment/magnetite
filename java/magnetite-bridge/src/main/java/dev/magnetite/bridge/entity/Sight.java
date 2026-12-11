package dev.magnetite.bridge.entity;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Set;
import org.bukkit.FluidCollisionMode;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.util.BlockIterator;
import org.bukkit.util.RayTraceResult;
import org.jspecify.annotations.Nullable;

/** What a living entity sees through world ray traces from its eyes, like CraftLivingEntity. */
@SuppressWarnings({"deprecation", "removal"})
public final class Sight {

    private Sight() {
    }

    /** Traces the blocks along the view. */
    public static @Nullable RayTraceResult rayTraceBlocks(LivingEntity self, double maxDistance,
            FluidCollisionMode fluids) {
        Location eye = self.getEyeLocation();
        return self.getWorld().rayTraceBlocks(eye, eye.getDirection(), maxDistance, fluids, false);
    }

    /** The block hit along the view, or null. */
    public static @Nullable Block targetBlockExact(LivingEntity self, int maxDistance, FluidCollisionMode fluids) {
        RayTraceResult hit = rayTraceBlocks(self, maxDistance, fluids);
        return hit == null ? null : hit.getHitBlock();
    }

    /** The face of the block hit along the view, or null. */
    public static @Nullable BlockFace targetBlockFace(LivingEntity self, int maxDistance, FluidCollisionMode fluids) {
        RayTraceResult hit = rayTraceBlocks(self, maxDistance, fluids);
        return hit == null ? null : hit.getHitBlockFace();
    }

    /** Maps the Paper fluid mode to the Bukkit one. */
    public static FluidCollisionMode fluid(com.destroystokyo.paper.block.TargetBlockInfo.FluidMode mode) {
        return switch (mode) {
            case NEVER -> FluidCollisionMode.NEVER;
            case SOURCE_ONLY -> FluidCollisionMode.SOURCE_ONLY;
            case ALWAYS -> FluidCollisionMode.ALWAYS;
        };
    }

    /** The block and face hit along the view, like Paper getTargetBlockInfo. */
    public static com.destroystokyo.paper.block.@Nullable TargetBlockInfo targetBlockInfo(LivingEntity self,
            int maxDistance, com.destroystokyo.paper.block.TargetBlockInfo.FluidMode mode) {
        RayTraceResult hit = rayTraceBlocks(self, maxDistance, fluid(mode));
        if (hit == null || hit.getHitBlock() == null || hit.getHitBlockFace() == null) {
            return null;
        }
        return new com.destroystokyo.paper.block.TargetBlockInfo(hit.getHitBlock(), hit.getHitBlockFace());
    }

    /** The blocks along the view up to a solid one like CraftLivingEntity getLineOfSight. */
    public static List<Block> lineOfSight(LivingEntity self, @Nullable Set<Material> transparent, int maxDistance,
            int keep) {
        int distance = maxDistance <= 0 || maxDistance > 120 ? 120 : maxDistance;
        List<Block> blocks = new ArrayList<>();
        Iterator<Block> itr = new BlockIterator(self, distance);
        while (itr.hasNext()) {
            Block block = itr.next();
            blocks.add(block);
            if (keep != 0 && blocks.size() > keep) {
                blocks.remove(0);
            }
            Material type = block.getType();
            boolean see = transparent == null ? type.isAir() : transparent.contains(type);
            if (!see) {
                break;
            }
        }
        return blocks;
    }

    /** The last block of the line of sight. */
    public static Block targetBlock(LivingEntity self, @Nullable Set<Material> transparent, int maxDistance) {
        List<Block> line = lineOfSight(self, transparent, maxDistance, 1);
        return line.get(line.size() - 1);
    }

    /** The last two blocks of the line of sight. */
    public static List<Block> lastTwoTargetBlocks(LivingEntity self, @Nullable Set<Material> transparent,
            int maxDistance) {
        List<Block> line = lineOfSight(self, transparent, maxDistance, 2);
        if (line.size() == 1) {
            line.add(0, line.get(0));
        }
        return line;
    }

    /** The entity along the view, blocks in the way or not. */
    public static @Nullable Entity targetEntity(LivingEntity self, int maxDistance, boolean ignoreBlocks) {
        RayTraceResult hit = rayTraceEntities(self, maxDistance, ignoreBlocks);
        return hit == null ? null : hit.getHitEntity();
    }

    /** Traces the entities along the view, a closer block hiding the entity. */
    public static @Nullable RayTraceResult rayTraceEntities(LivingEntity self, int maxDistance, boolean ignoreBlocks) {
        Location eye = self.getEyeLocation();
        int id = self.getEntityId();
        RayTraceResult hit = self.getWorld().rayTraceEntities(eye, eye.getDirection(), maxDistance, 0,
                e -> e != self && e.getEntityId() != id);
        if (hit == null || ignoreBlocks) {
            return hit;
        }
        RayTraceResult block = rayTraceBlocks(self, maxDistance, FluidCollisionMode.NEVER);
        if (block != null && eye.toVector().distanceSquared(block.getHitPosition())
                < eye.toVector().distanceSquared(hit.getHitPosition())) {
            return null;
        }
        return hit;
    }

    /** The entity and the point hit along the view. */
    public static com.destroystokyo.paper.entity.@Nullable TargetEntityInfo targetEntityInfo(LivingEntity self,
            int maxDistance, boolean ignoreBlocks) {
        RayTraceResult hit = rayTraceEntities(self, maxDistance, ignoreBlocks);
        if (hit == null || hit.getHitEntity() == null) {
            return null;
        }
        return new com.destroystokyo.paper.entity.TargetEntityInfo(hit.getHitEntity(), hit.getHitPosition());
    }

    /** Whether the eyes see another entity, using its eyes when it has any. */
    public static boolean hasLineOfSight(LivingEntity self, Entity other) {
        if (other.getWorld() != self.getWorld()) {
            return false;
        }
        Location target = other instanceof LivingEntity living ? living.getEyeLocation() : other.getLocation();
        return self.getWorld().lineOfSightExists(self.getEyeLocation(), target);
    }

    /** Whether the eyes see a point. */
    public static boolean hasLineOfSight(LivingEntity self, Location location) {
        return location.getWorld() == self.getWorld()
                && self.getWorld().lineOfSightExists(self.getEyeLocation(), location);
    }
}
