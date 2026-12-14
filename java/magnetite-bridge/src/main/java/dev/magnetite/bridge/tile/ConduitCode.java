package dev.magnetite.bridge.tile;

import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import org.bukkit.Bukkit;
import org.bukkit.Fluid;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Tag;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.entity.LivingEntity;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** The Conduit methods, read from the frame around it. */
final class ConduitCode implements TileCode {

    private static final String TARGET = "Target";
    private static final int ACTIVE_BLOCKS = 16;
    private static final int HUNTING_BLOCKS = 42;
    private static final int HUNTING_RANGE = 8;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "isActive" -> {
                return frame(t).size() >= ACTIVE_BLOCKS;
            }
            case "isHunting" -> {
                return frame(t).size() >= HUNTING_BLOCKS;
            }
            case "getFrameBlocks" -> {
                return frame(t);
            }
            case "getFrameBlockCount" -> {
                return frame(t).size();
            }
            case "getRange" -> {
                return frame(t).size() / 7 * 16;
            }
            case "setTarget" -> {
                UUID now = TileAccess.uuid(t.data().get(TARGET));
                UUID next = a[0] == null ? null : ((LivingEntity) a[0]).getUniqueId();
                if (next == null ? now == null : next.equals(now)) {
                    return false;
                }
                t.put(TARGET, next == null ? null : TileAccess.ints(next));
                return true;
            }
            case "getTarget" -> {
                return target(t);
            }
            case "hasTarget" -> {
                LivingEntity target = target(t);
                return target != null && !target.isDead();
            }
            case "getHuntingArea" -> {
                return new BoundingBox(t.x(), t.y(), t.z(), t.x() + 1, t.y() + 1, t.z() + 1).expand(HUNTING_RANGE);
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static @Nullable LivingEntity target(TileAccess t) {
        UUID id = TileAccess.uuid(t.data().get(TARGET));
        World world = t.world();
        return id != null && world != null && world.getEntity(id) instanceof LivingEntity living ? living : null;
    }

    // The frame blocks that power the conduit, none unless water fills the cube around it.
    private static List<Block> frame(TileAccess t) {
        t.requireLive();
        List<Block> out = new ArrayList<>();
        World world = t.world();
        Tag<Material> frames = Bukkit.getTag(Tag.REGISTRY_BLOCKS, NamespacedKey.minecraft("conduit_effect_block"),
                Material.class);
        if (!t.placed() || world == null || frames == null || !inWater(world, t)) {
            return out;
        }
        for (int x = -2; x <= 2; x++) {
            for (int y = -2; y <= 2; y++) {
                for (int z = -2; z <= 2; z++) {
                    Block block = ring(x, y, z) ? world.getBlockAt(t.x() + x, t.y() + y, t.z() + z) : null;
                    if (block != null && frames.isTagged(block.getType())) {
                        out.add(block);
                    }
                }
            }
        }
        return out;
    }

    // The three rings two blocks away, each in one plane through the conduit.
    private static boolean ring(int x, int y, int z) {
        int far = Math.max(Math.abs(x), Math.max(Math.abs(y), Math.abs(z)));
        return far == 2 && (x == 0 || y == 0 || z == 0);
    }

    private static boolean inWater(World world, TileAccess t) {
        for (int x = -1; x <= 1; x++) {
            for (int y = -1; y <= 1; y++) {
                for (int z = -1; z <= 1; z++) {
                    if (world.getFluidData(t.x() + x, t.y() + y, t.z() + z).getFluidType() != Fluid.WATER) {
                        return false;
                    }
                }
            }
        }
        return true;
    }
}
