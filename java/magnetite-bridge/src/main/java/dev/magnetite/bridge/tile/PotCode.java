package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.EnumMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import org.bukkit.Material;
import org.bukkit.Tag;
import org.bukkit.block.DecoratedPot;
import org.bukkit.block.DecoratedPot.Side;
import org.jspecify.annotations.Nullable;

/** The DecoratedPot methods over the saved sherds, where a brick stands for none. */
final class PotCode implements TileCode {

    private static final String SHERDS = "sherds";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getSherd" -> {
                Preconditions.checkArgument(a[0] != null, "face must not be null");
                return sherds(t).get((Side) a[0]);
            }
            case "getSherds" -> {
                return sherds(t);
            }
            case "getShards" -> {
                return List.copyOf(sherds(t).values());
            }
            case "setSherd" -> {
                Preconditions.checkArgument(a[0] != null, "face must not be null");
                Material sherd = a[1] == null ? Material.BRICK : (Material) a[1];
                Preconditions.checkArgument(sherd == Material.BRICK || Tag.ITEMS_DECORATED_POT_SHERDS.isTagged(sherd),
                        "sherd is not a valid sherd material: %s", sherd);
                Map<Side, Material> all = sherds(t);
                all.put((Side) a[0], sherd);
                write(t, all);
                return null;
            }
            case "startWobble" -> {
                Preconditions.checkArgument(a[0] != null, "style must not be null");
                t.requirePlaced();
                t.act(TileAction.WOBBLE, a[0] == DecoratedPot.WobbleStyle.NEGATIVE ? 1 : 0, 0);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static Map<Side, Material> sherds(TileAccess t) {
        Map<Side, Material> out = new EnumMap<>(Side.class);
        Map<String, Object> saved = t.peek(SHERDS);
        for (Side side : Side.values()) {
            Material m = saved.get(side.name().toLowerCase(Locale.ROOT)) instanceof String id
                    ? Material.matchMaterial(id) : null;
            out.put(side, m == null ? Material.BRICK : m);
        }
        return out;
    }

    private static void write(TileAccess t, Map<Side, Material> sherds) {
        Map<String, Object> out = Nbt.compound();
        sherds.forEach((side, m) -> out.put(side.name().toLowerCase(Locale.ROOT), m.getKey().toString()));
        boolean plain = sherds.values().stream().allMatch(m -> m == Material.BRICK);
        t.put(SHERDS, plain ? null : out);
    }
}
