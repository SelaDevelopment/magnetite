package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import java.util.List;
import org.bukkit.block.BlockFace;
import org.jspecify.annotations.Nullable;

/** The Bell methods, where the bell never resonates because raiders do not glow yet. */
final class BellCode implements TileCode {

    // Faces in the order Rust numbers directions.
    private static final List<BlockFace> FACES = List.of(BlockFace.DOWN, BlockFace.UP, BlockFace.NORTH,
            BlockFace.SOUTH, BlockFace.WEST, BlockFace.EAST);

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "ring" -> {
                BlockFace face = (BlockFace) a[1];
                Preconditions.checkArgument(face == null || face.isCartesian(),
                        "direction must be cartesian, given %s", face);
                return t.act(TileAction.BELL, face == null ? -1 : FACES.indexOf(face), 0) != 0;
            }
            case "isShaking" -> {
                return t.act(TileAction.BELL_TICKS, 0, -1) >= 0;
            }
            case "getShakingTicks" -> {
                return Math.max(t.act(TileAction.BELL_TICKS, 0, -1), 0);
            }
            case "isResonating" -> {
                return false;
            }
            case "getResonatingTicks" -> {
                return 0;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
