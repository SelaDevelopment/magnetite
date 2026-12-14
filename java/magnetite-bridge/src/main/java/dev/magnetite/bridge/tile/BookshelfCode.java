package dev.magnetite.bridge.tile;

import org.bukkit.block.BlockFace;
import org.bukkit.block.data.Directional;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** What a chiseled bookshelf adds to its inventory. */
final class BookshelfCode implements TileCode {

    private static final String LAST = "last_interacted_slot";
    private static final int ROWS = 2;
    private static final int COLUMNS = 3;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getLastInteractedSlot" -> {
                return t.number(LAST, -1);
            }
            case "setLastInteractedSlot" -> {
                t.put(LAST, a[0]);
                return null;
            }
            case "getSlot" -> {
                return slot(t.block() instanceof Directional d ? d.getFacing() : BlockFace.NORTH, (Vector) a[0]);
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    // The book a point of the block lies on, seen from the front.
    private static int slot(BlockFace facing, Vector at) {
        double across = switch (facing) {
            case NORTH -> 1 - at.getX();
            case SOUTH -> at.getX();
            case WEST -> at.getZ();
            case EAST -> 1 - at.getZ();
            default -> -1;
        };
        if (across < 0) {
            return -1;
        }
        return section(1 - at.getY(), ROWS) * COLUMNS + section(across, COLUMNS);
    }

    private static int section(double part, int count) {
        return Math.clamp((int) Math.floor(part * count), 0, count - 1);
    }
}
