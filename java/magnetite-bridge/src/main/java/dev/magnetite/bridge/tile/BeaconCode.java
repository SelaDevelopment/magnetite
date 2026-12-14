package dev.magnetite.bridge.tile;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** The Beacon methods over its saved effects, levels and range. */
final class BeaconCode implements TileCode {

    private static final String PRIMARY = "primary_effect";
    private static final String SECONDARY = "secondary_effect";
    private static final String LEVELS = "Levels";
    private static final String RANGE = "Paper.Range";
    private static final int FULL = 4;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        int levels = t.number(LEVELS, 0);
        PotionEffectType primary = effect(t.data().get(PRIMARY));
        PotionEffectType secondary = effect(t.data().get(SECONDARY));
        switch (name) {
            case "getEntitiesInRange" -> {
                return inRange(t);
            }
            case "getTier" -> {
                return levels;
            }
            case "getPrimaryEffect" -> {
                int amplifier = levels >= FULL && primary != null && primary.equals(secondary) ? 1 : 0;
                return primary == null ? null : new PotionEffect(primary, ticks(levels), amplifier, true, true);
            }
            case "getSecondaryEffect" -> {
                boolean own = levels >= FULL && secondary != null && !secondary.equals(primary);
                return own ? new PotionEffect(secondary, ticks(levels), 0, true, true) : null;
            }
            case "setPrimaryEffect" -> {
                t.put(PRIMARY, a[0] == null ? null : ((PotionEffectType) a[0]).getKey().toString());
                return null;
            }
            case "setSecondaryEffect" -> {
                t.put(SECONDARY, a[0] == null ? null : ((PotionEffectType) a[0]).getKey().toString());
                return null;
            }
            case "getEffectRange" -> {
                return range(t.data());
            }
            case "setEffectRange" -> {
                t.put(RANGE, a[0]);
                return null;
            }
            case "resetEffectRange" -> {
                t.put(RANGE, null);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static int ticks(int levels) {
        return (9 + levels * 2) * 20;
    }

    private static @Nullable PotionEffectType effect(@Nullable Object id) {
        NamespacedKey key = id instanceof String s ? NamespacedKey.fromString(s) : null;
        return key == null ? null : Registry.MOB_EFFECT.get(key);
    }

    private static double range(Map<String, Object> data) {
        if (data.get(RANGE) instanceof Number n && n.doubleValue() >= 0) {
            return n.doubleValue();
        }
        return data.get(LEVELS) instanceof Number n ? n.intValue() * 10 + 10 : 10;
    }

    // The players the beacon reaches, its box goes up to the build height.
    private static Collection<LivingEntity> inRange(TileAccess t) {
        t.requireLive();
        Map<String, Object> now = t.now();
        World world = t.world();
        if (now == null || world == null) {
            return new ArrayList<>();
        }
        double r = range(now);
        BoundingBox box = new BoundingBox(t.x() - r, t.y() - r, t.z() - r, t.x() + 1 + r,
                t.y() + 1 + r + (world.getMaxHeight() - world.getMinHeight()), t.z() + 1 + r);
        List<LivingEntity> out = new ArrayList<>();
        for (Player p : world.getPlayers()) {
            if (box.overlaps(p.getBoundingBox())) {
                out.add(p);
            }
        }
        return out;
    }
}
