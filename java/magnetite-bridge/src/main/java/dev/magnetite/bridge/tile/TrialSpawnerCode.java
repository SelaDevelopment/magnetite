package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.function.Function;
import org.bukkit.Bukkit;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.type.TrialSpawner;
import org.bukkit.entity.Entity;
import org.jspecify.annotations.Nullable;

/** The TrialSpawner methods over its saved state. */
final class TrialSpawnerCode implements TileCode {

    /** Saved key of the range players are seen in. */
    static final String RANGE = "required_player_range";
    /** Range of a spawner that saves none. */
    static final int VANILLA_RANGE = 14;

    private static final String COOLDOWN_END = "cooldown_ends_at";
    private static final String NEXT_SPAWN = "next_mob_spawns_at";
    private static final String COOLDOWN = "target_cooldown_length";
    private static final String PLAYERS = "registered_players";
    private static final String MOBS = "current_mobs";
    private static final int VANILLA_COOLDOWN = 36000;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        return switch (name) {
            case "getCooldownEnd" -> t.number(COOLDOWN_END, 0L);
            case "getNextSpawnAttempt" -> t.number(NEXT_SPAWN, 0L);
            case "getCooldownLength" -> t.number(COOLDOWN, VANILLA_COOLDOWN);
            case "getRequiredPlayerRange" -> t.number(RANGE, VANILLA_RANGE);
            case "getTrackedPlayers" -> found(t, PLAYERS, Bukkit::getPlayer);
            case "getTrackedEntities" -> found(t, MOBS, Bukkit::getEntity);
            case "isTrackingPlayer" -> TileAccess.uuids(t.data().get(PLAYERS)).contains(id(a[0], "Player"));
            case "isTrackingEntity" -> TileAccess.uuids(t.data().get(MOBS)).contains(id(a[0], "Entity"));
            case "isOminous" -> t.block() instanceof TrialSpawner s && s.isOminous();
            case "getNormalConfiguration" -> new TrialConfig(t, "normal_config");
            case "getOminousConfiguration" -> new TrialConfig(t, "ominous_config");
            default -> set(t, name, a);
        };
    }

    private static @Nullable Object set(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "setCooldownEnd" -> t.put(COOLDOWN_END, a[0]);
            case "setNextSpawnAttempt" -> t.put(NEXT_SPAWN, a[0]);
            case "setCooldownLength" -> t.put(COOLDOWN, a[0]);
            case "setRequiredPlayerRange" -> t.put(RANGE, a[0]);
            case "startTrackingPlayer" -> track(t, PLAYERS, id(a[0], "Player"), true);
            case "stopTrackingPlayer" -> track(t, PLAYERS, id(a[0], "Player"), false);
            case "startTrackingEntity" -> track(t, MOBS, id(a[0], "Entity"), true);
            case "stopTrackingEntity" -> track(t, MOBS, id(a[0], "Entity"), false);
            case "setOminous" -> {
                BlockData data = t.block();
                if (data instanceof TrialSpawner s) {
                    s.setOminous((Boolean) a[0]);
                    t.block(data);
                }
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
        return null;
    }

    private static UUID id(@Nullable Object entity, String what) {
        Preconditions.checkArgument(entity != null, "%s cannot be null", what);
        return ((Entity) entity).getUniqueId();
    }

    private static <E> Set<E> found(TileAccess t, String key, Function<UUID, @Nullable E> find) {
        Set<E> out = new LinkedHashSet<>();
        TileAccess.uuids(t.data().get(key)).stream().map(find).filter(Objects::nonNull).forEach(out::add);
        return out;
    }

    private static void track(TileAccess t, String key, UUID id, boolean tracked) {
        List<UUID> ids = TileAccess.uuids(t.data().get(key));
        if (tracked ? !ids.contains(id) && ids.add(id) : ids.remove(id)) {
            t.put(key, ids.isEmpty() ? null : TileAccess.uuidTags(ids));
        }
    }
}
