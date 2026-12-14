package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Wire;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Creaking;
import org.jspecify.annotations.Nullable;

/** The CreakingHeart methods, which act on the placed heart at once. */
final class HeartCode implements TileCode {

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getCreaking" -> {
                Map<String, Object> now = t.now();
                return now == null ? null : creaking(t, TileAccess.uuid(now.get("creaking")));
            }
            case "setCreaking" -> {
                t.requirePlaced();
                bind(t, (Creaking) a[0]);
                return null;
            }
            case "spawnCreaking" -> {
                t.requirePlaced();
                Wire.Reader in = t.act(t.action(TileAction.HEART_SPAWN, 0));
                return in == null || in.i32() == 0 ? null : creaking(t, new UUID(in.i64(), in.i64()));
            }
            case "spreadResin" -> {
                t.requirePlaced();
                Wire.Reader in = t.act(t.action(TileAction.HEART_RESIN, 0));
                return in == null || in.i32() == 0 ? null : new Location(t.world(), in.i32(), in.i32(), in.i32());
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static @Nullable Creaking creaking(TileAccess t, @Nullable UUID id) {
        World world = t.world();
        return id != null && world != null && world.getEntity(id) instanceof Creaking c ? c : null;
    }

    private static void bind(TileAccess t, @Nullable Creaking creaking) {
        Wire.Writer input = t.action(TileAction.HEART_BIND, creaking == null ? 0 : 1);
        if (creaking != null) {
            Preconditions.checkArgument(Objects.equals(t.world(), creaking.getWorld()),
                    "the location of the creaking must be in the same world as this CreakingHeart");
            UUID id = creaking.getUniqueId();
            input.i64(id.getMostSignificantBits()).i64(id.getLeastSignificantBits());
        }
        t.act(input);
    }
}
