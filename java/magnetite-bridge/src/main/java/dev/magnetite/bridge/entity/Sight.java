package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.block.TargetBlockInfo;
import com.destroystokyo.paper.entity.TargetEntityInfo;
import com.google.common.base.Preconditions;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Set;
import org.bukkit.FluidCollisionMode;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Tag;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.ArmorStand;
import org.bukkit.entity.Cushion;
import org.bukkit.entity.EnderCrystal;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.EnderDragonPart;
import org.bukkit.entity.Entity;
import org.bukkit.entity.FallingBlock;
import org.bukkit.entity.Hanging;
import org.bukkit.entity.Interaction;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.ShulkerBullet;
import org.bukkit.entity.TNTPrimed;
import org.bukkit.entity.Vehicle;
import org.bukkit.util.BlockIterator;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** What a living entity sees through world ray traces from its eyes. */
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

    /** The block hit along the view. */
    public static @Nullable Block targetBlockExact(LivingEntity self, int maxDistance, FluidCollisionMode fluids) {
        RayTraceResult hit = rayTraceBlocks(self, maxDistance, fluids);
        return hit == null ? null : hit.getHitBlock();
    }

    /** The face of the block hit along the view. */
    public static @Nullable BlockFace targetBlockFace(LivingEntity self, int maxDistance, FluidCollisionMode fluids) {
        RayTraceResult hit = rayTraceBlocks(self, maxDistance, fluids);
        return hit == null ? null : hit.getHitBlockFace();
    }

    /** Maps the Paper fluid mode to the Bukkit one. */
    public static FluidCollisionMode fluid(TargetBlockInfo.FluidMode mode) {
        return switch (mode) {
            case NEVER -> FluidCollisionMode.NEVER;
            case SOURCE_ONLY -> FluidCollisionMode.SOURCE_ONLY;
            case ALWAYS -> FluidCollisionMode.ALWAYS;
        };
    }

    /** The block and face hit along the view. */
    public static @Nullable TargetBlockInfo targetBlockInfo(LivingEntity self,
            int maxDistance, TargetBlockInfo.FluidMode mode) {
        RayTraceResult hit = rayTraceBlocks(self, maxDistance, fluid(mode));
        if (hit == null || hit.getHitBlock() == null || hit.getHitBlockFace() == null) {
            return null;
        }
        return new TargetBlockInfo(hit.getHitBlock(), hit.getHitBlockFace());
    }

    /** The blocks along the view up to a solid one. */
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

    /** The entity along the view. */
    public static @Nullable Entity targetEntity(LivingEntity self, int maxDistance, boolean ignoreBlocks) {
        RayTraceResult hit = rayTraceEntities(self, maxDistance, ignoreBlocks);
        return hit == null ? null : hit.getHitEntity();
    }

    /** Traces the entities along the view that a crosshair can point at. */
    public static @Nullable RayTraceResult rayTraceEntities(LivingEntity self, int maxDistance, boolean ignoreBlocks) {
        Preconditions.checkArgument(maxDistance >= 1 && maxDistance <= 120, "maxDistance must be between 1-120");
        Location eye = self.getEyeLocation();
        Vector start = eye.toVector();
        Vector look = eye.getDirection();
        int id = self.getEntityId();
        RayTraceResult hit = null;
        double best = 0;
        BoundingBox reach = self.getBoundingBox().expandDirectional(look.clone().multiply(maxDistance)).expand(1);
        for (Entity e : self.getWorld().getNearbyEntities(reach, e -> e.getEntityId() != id && pickable(e))) {
            BoundingBox box = e.getBoundingBox();
            if (e instanceof Projectile) {
                box.expand(1);
            }
            // A box around the eyes is never hit.
            RayTraceResult at = box.contains(start) ? null : box.rayTrace(start, look, maxDistance);
            if (at == null) {
                continue;
            }
            double distance = start.distanceSquared(at.getHitPosition());
            if (hit == null || distance < best) {
                hit = new RayTraceResult(at.getHitPosition(), e);
                best = distance;
            }
        }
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

    // True for entities a crosshair can point at.
    private static boolean pickable(Entity e) {
        return switch (e) {
            case EnderDragon _ -> false;
            case ArmorStand stand -> !stand.isMarker();
            case Player player -> player.getGameMode() != GameMode.SPECTATOR;
            case ShulkerBullet _ -> true;
            case Projectile _ -> Tag.ENTITY_TYPES_REDIRECTABLE_PROJECTILE.isTagged(e.getType());
            case LivingEntity _, EnderDragonPart _, EnderCrystal _, Hanging _, Cushion _, Interaction _, FallingBlock _,
                    TNTPrimed _, Vehicle _ -> true;
            default -> false;
        };
    }

    /** The entity and the point hit along the view. */
    public static @Nullable TargetEntityInfo targetEntityInfo(LivingEntity self,
            int maxDistance, boolean ignoreBlocks) {
        RayTraceResult hit = rayTraceEntities(self, maxDistance, ignoreBlocks);
        if (hit == null || hit.getHitEntity() == null) {
            return null;
        }
        return new TargetEntityInfo(hit.getHitEntity(), hit.getHitPosition());
    }

    /** Whether the eyes see another entity. */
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
