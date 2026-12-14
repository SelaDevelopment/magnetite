package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Wire;
import java.util.UUID;
import org.bukkit.Bukkit;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.Directional;
import org.bukkit.block.data.Rotatable;
import org.bukkit.block.data.type.WallSign;
import org.bukkit.block.sign.Side;
import org.bukkit.entity.Player;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** The Sign methods, with who edits the placed sign. */
final class SignCode implements TileCode {

    private static final String WAXED = "is_waxed";
    private static final String OPERATOR = "allow_op_features";
    // How far the middle of a wall sign is behind the middle of its block.
    private static final double WALL_DEPTH = 7.0 / 16;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getSide" -> {
                Preconditions.checkArgument(a[0] != null, "side == null");
                return new SignText(t, (Side) a[0]);
            }
            case "getTargetSide" -> {
                t.requireLive();
                Preconditions.checkArgument(a[0] != null, "player cannot be null");
                Player player = (Player) a[0];
                return new SignText(t, facing(t, player.getX(), player.getZ()));
            }
            case "getInteractableSideFor" -> {
                t.requirePlaced();
                return facing(t, (Double) a[0], (Double) a[1]);
            }
            case "isWaxed" -> {
                return t.flag(WAXED, false);
            }
            case "setWaxed" -> {
                t.flag(WAXED, a[0]);
                return null;
            }
            case "isOperatorFeaturesAllowed" -> {
                return t.flag(OPERATOR, false);
            }
            case "setOperatorFeaturesAllowed" -> {
                t.flag(OPERATOR, a[0]);
                return null;
            }
            case "getAllowedEditor" -> {
                UUID id = editor(t);
                return id == null ? null : Bukkit.getPlayer(id);
            }
            case "getAllowedEditorUniqueId" -> {
                return editor(t);
            }
            case "setAllowedEditorUniqueId" -> {
                UUID id = (UUID) a[0];
                Wire.Writer input = t.action(TileAction.EDITOR_SET, id == null ? 0 : 1);
                if (id != null) {
                    input.i64(id.getMostSignificantBits()).i64(id.getLeastSignificantBits());
                }
                t.act(input);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static @Nullable UUID editor(TileAccess t) {
        Wire.Reader in = t.act(t.action(TileAction.EDITOR, 0));
        return in == null || in.i32() == 0 ? null : new UUID(in.i64(), in.i64());
    }

    // The side that looks at a point.
    private static Side facing(TileAccess t, double x, double z) {
        BlockData block = t.block();
        BlockFace front = block instanceof Directional d ? d.getFacing()
                : block instanceof Rotatable r ? r.getRotation() : BlockFace.SOUTH;
        Vector look = front.getDirection();
        double depth = block instanceof WallSign ? WALL_DEPTH : 0;
        double dx = x - (t.x() + 0.5 - look.getX() * depth);
        double dz = z - (t.z() + 0.5 - look.getZ() * depth);
        return dx * look.getX() + dz * look.getZ() >= 0 ? Side.FRONT : Side.BACK;
    }
}
