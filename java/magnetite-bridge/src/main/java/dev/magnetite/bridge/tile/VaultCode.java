package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.inventory.TileInventories;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import org.bukkit.Material;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootTable;
import org.jspecify.annotations.Nullable;

/** The Vault methods over its saved config, rewarded players and shown item. */
final class VaultCode implements TileCode {

    private static final String CONFIG = "config";
    private static final String SERVER = "server_data";
    private static final String SHARED = "shared_data";
    private static final String NEAR = "activation_range";
    private static final String FAR = "deactivation_range";
    private static final String KEY = "key_item";
    private static final String TABLE = "loot_table";
    private static final String SHOWN_TABLE = "override_loot_table_to_display";
    private static final String RESUMES = "state_updating_resumes_at";
    private static final String REWARDED = "rewarded_players";
    private static final String CONNECTED = "connected_players";
    private static final String SHOWN = "display_item";
    private static final String VANILLA_TABLE = "minecraft:chests/trial_chambers/reward";
    private static final double VANILLA_NEAR = 4.0;
    private static final double VANILLA_FAR = 4.5;
    private static final int MOST_REWARDED = 128;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        return switch (name) {
            case "getActivationRange" -> near(t);
            case "getDeactivationRange" -> far(t);
            case "getKeyItem" -> {
                ItemStack key = TileInventories.item(t.peek(CONFIG).get(KEY));
                yield key == null ? new ItemStack(Material.TRIAL_KEY) : key;
            }
            case "getLootTable" -> TileAccess.table(t.peek(CONFIG).getOrDefault(TABLE, VANILLA_TABLE));
            case "getDisplayedLootTable" -> TileAccess.table(t.peek(CONFIG).get(SHOWN_TABLE));
            case "getNextStateUpdateTime" -> t.peek(SERVER).get(RESUMES) instanceof Number n ? n.longValue() : 0L;
            case "getDisplayedItem" -> {
                ItemStack shown = TileInventories.item(t.peek(SHARED).get(SHOWN));
                yield shown == null ? ItemStack.empty() : shown;
            }
            case "getConnectedPlayers" -> Set.copyOf(TileAccess.uuids(t.peek(SHARED).get(CONNECTED)));
            case "hasConnectedPlayer" -> TileAccess.uuids(t.peek(SHARED).get(CONNECTED)).contains((UUID) a[0]);
            case "getRewardedPlayers" -> Set.copyOf(rewarded(t));
            case "hasRewardedPlayer" -> rewarded(t).contains((UUID) a[0]);
            case "addRewardedPlayer" -> {
                Preconditions.checkArgument(a[0] != null, "playerUUID must not be null");
                yield reward(t, (UUID) a[0]);
            }
            case "removeRewardedPlayer" -> {
                Preconditions.checkArgument(a[0] != null, "playerUUID must not be null");
                List<UUID> players = rewarded(t);
                yield players.remove((UUID) a[0]) && set(t, SERVER, REWARDED, TileAccess.uuidTags(players));
            }
            default -> set(t, name, a);
        };
    }

    private static @Nullable Object set(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "setActivationRange" -> {
                double range = (Double) a[0];
                Preconditions.checkArgument(Double.isFinite(range), "activation range must not be NaN or infinite");
                Preconditions.checkArgument(range <= far(t),
                        "New activation range (%s) must be less or equal to deactivation range (%s)", range, far(t));
                set(t, CONFIG, NEAR, range);
            }
            case "setDeactivationRange" -> {
                double range = (Double) a[0];
                Preconditions.checkArgument(Double.isFinite(range), "deactivation range must not be NaN or infinite");
                Preconditions.checkArgument(range >= near(t),
                        "New deactivation range (%s) must be more or equal to activation range (%s)", range, near(t));
                set(t, CONFIG, FAR, range);
            }
            case "setKeyItem" -> {
                Preconditions.checkArgument(a[0] != null, "key must not be null");
                set(t, CONFIG, KEY, TileInventories.tag((ItemStack) a[0]));
            }
            case "setLootTable" -> {
                Preconditions.checkArgument(a[0] != null, "lootTable must not be null");
                set(t, CONFIG, TABLE, TileAccess.key((LootTable) a[0]));
            }
            case "setDisplayedLootTable" -> set(t, CONFIG, SHOWN_TABLE, TileAccess.key((LootTable) a[0]));
            case "setNextStateUpdateTime" -> set(t, SERVER, RESUMES, a[0]);
            case "setDisplayedItem" -> {
                Preconditions.checkArgument(a[0] != null, "displayedItem must not be null");
                set(t, SHARED, SHOWN, TileInventories.tag((ItemStack) a[0]));
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
        return null;
    }

    private static double near(TileAccess t) {
        return t.peek(CONFIG).get(NEAR) instanceof Number n ? n.doubleValue() : VANILLA_NEAR;
    }

    private static double far(TileAccess t) {
        return t.peek(CONFIG).get(FAR) instanceof Number n ? n.doubleValue() : VANILLA_FAR;
    }

    private static List<UUID> rewarded(TileAccess t) {
        return TileAccess.uuids(t.peek(SERVER).get(REWARDED));
    }

    private static boolean reward(TileAccess t, UUID player) {
        List<UUID> players = rewarded(t);
        if (players.contains(player)) {
            return false;
        }
        players.add(player);
        // The player who was rewarded first makes room.
        if (players.size() > MOST_REWARDED) {
            players.removeFirst();
        }
        return set(t, SERVER, REWARDED, TileAccess.uuidTags(players));
    }

    private static boolean set(TileAccess t, String part, String key, @Nullable Object value) {
        if (value == null) {
            t.child(part).remove(key);
        } else {
            t.child(part).put(key, value);
        }
        t.changed();
        return true;
    }
}
