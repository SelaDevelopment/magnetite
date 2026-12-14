package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import java.util.Objects;
import org.bukkit.Location;
import org.jspecify.annotations.Nullable;

/** The EndGateway methods over the saved exit. */
final class GatewayCode implements TileCode {

    private static final String EXIT = "exit_portal";
    private static final String EXACT = "ExactTeleport";
    private static final String AGE = "Age";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getExitLocation" -> {
                return t.data().get(EXIT) instanceof int[] p && p.length == 3 ? t.location(p[0], p[1], p[2]) : null;
            }
            case "setExitLocation" -> {
                Location at = (Location) a[0];
                Preconditions.checkArgument(
                        at == null || !t.placed() || Objects.equals(at.getWorld(), t.world()),
                        "Cannot set exit location to different world");
                t.put(EXIT, at == null ? null : new int[] {at.getBlockX(), at.getBlockY(), at.getBlockZ()});
                return null;
            }
            case "isExactTeleport" -> {
                return t.flag(EXACT, false);
            }
            case "setExactTeleport" -> {
                t.flag(EXACT, a[0]);
                return null;
            }
            case "getAge" -> {
                return t.number(AGE, 0L);
            }
            case "setAge" -> {
                t.put(AGE, a[0]);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
