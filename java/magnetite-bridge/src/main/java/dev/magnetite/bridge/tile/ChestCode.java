package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.inventory.TileInventories;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.type.Chest;
import org.bukkit.entity.Cat;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** What a chest adds to a container, its own half and whether something keeps it shut. */
final class ChestCode implements TileCode {

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getBlockInventory" -> {
                if (!t.placed() || t.live() < 0 || t.world() == null) {
                    return t.inventory(true);
                }
                return TileInventories.half(t.live(), t.x(), t.y(), t.z(), left(t.world(), t), holder(t));
            }
            case "isBlocked" -> {
                World world = t.world();
                return t.placed() && t.live() >= 0 && world != null && blocked(world, t);
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static @Nullable InventoryHolder holder(TileAccess t) {
        return t.state() instanceof InventoryHolder h ? h : null;
    }

    // The right half holds the first slots of a double chest.
    private static boolean left(World world, TileAccess t) {
        return world.getBlockData(t.x(), t.y(), t.z()) instanceof Chest c && c.getType() == Chest.Type.LEFT;
    }

    private static boolean blocked(World world, TileAccess t) {
        Block block = world.getBlockAt(t.x(), t.y(), t.z());
        if (shut(block)) {
            return true;
        }
        if (!(t.block() instanceof Chest own) || own.getType() == Chest.Type.SINGLE) {
            return false;
        }
        Block other = block.getRelative(partner(own));
        return other.getType() == t.block().getMaterial() && other.getBlockData() instanceof Chest c
                && c.getType() != Chest.Type.SINGLE && partner(c) == partner(own).getOppositeFace() && shut(other);
    }

    // The side the other half is on, clockwise of the front for a left half.
    private static BlockFace partner(Chest half) {
        BlockFace clockwise = switch (half.getFacing()) {
            case NORTH -> BlockFace.EAST;
            case EAST -> BlockFace.SOUTH;
            case SOUTH -> BlockFace.WEST;
            default -> BlockFace.NORTH;
        };
        return half.getType() == Chest.Type.LEFT ? clockwise : clockwise.getOppositeFace();
    }

    // A solid block above or a sitting cat keeps a chest shut.
    private static boolean shut(Block chest) {
        Block above = chest.getRelative(BlockFace.UP);
        return above.getType().isOccluding() || chest.getWorld()
                .getNearbyEntities(BoundingBox.of(above), e -> e instanceof Cat cat && cat.isSitting()).stream()
                .findAny().isPresent();
    }
}
