package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.LootRules;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import org.bukkit.loot.LootTable;
import org.jspecify.annotations.Nullable;

/** The Lootable methods and the refill record Paper keeps next to a loot table. */
final class LootCode implements TileCode {

    private static final String TABLE = "LootTable";
    private static final String SEED = "LootTableSeed";
    private static final String REFILL = "Paper.LootableData";
    private static final String LAST_FILL = "lastFill";
    private static final String NEXT_REFILL = "nextRefill";
    private static final String LOOTED = "lootedPlayers";
    private static final String PLAYER = "UUID";
    private static final String TIME = "Time";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getLootTable" -> {
                return TileAccess.table(t.data().get(TABLE));
            }
            case "setLootTable" -> {
                setTable(t, (LootTable) a[0], a.length > 1 ? (Long) a[1] : t.number(SEED, 0L));
                return null;
            }
            case "getSeed" -> {
                return t.number(SEED, 0L);
            }
            case "setSeed" -> {
                t.put(SEED, (Long) a[0] == 0 ? null : a[0]);
                return null;
            }
            case "isRefillEnabled" -> {
                return LootRules.current().refill();
            }
            case "hasBeenFilled" -> {
                return time(t, LAST_FILL) != -1;
            }
            case "getLastFilled" -> {
                return time(t, LAST_FILL);
            }
            case "getNextRefill" -> {
                return time(t, NEXT_REFILL);
            }
            case "setNextRefill" -> {
                long before = time(t, NEXT_REFILL);
                set(t, NEXT_REFILL, (Long) a[0] == -1 ? null : a[0]);
                return before;
            }
            case "hasPendingRefill" -> {
                long next = time(t, NEXT_REFILL);
                return next != -1 && next > time(t, LAST_FILL);
            }
            case "canPlayerLoot" -> {
                return LootRules.current().allows(lastLooted(t, (UUID) a[0]));
            }
            case "hasPlayerLooted" -> {
                return lastLooted(t, (UUID) a[0]) != null;
            }
            case "getLastLooted" -> {
                return lastLooted(t, (UUID) a[0]);
            }
            case "setHasPlayerLooted" -> {
                return looted(t, Objects.requireNonNull((UUID) a[0], "player"), (Boolean) a[1]);
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static void setTable(TileAccess t, @Nullable LootTable table, long seed) {
        t.put(TABLE, TileAccess.key(table));
        t.put(SEED, table == null || seed == 0 ? null : seed);
    }

    private static long time(TileAccess t, String key) {
        return t.peek(REFILL).get(key) instanceof Number n ? n.longValue() : -1;
    }

    private static void set(TileAccess t, String key, @Nullable Object value) {
        Map<String, Object> refill = t.child(REFILL);
        if (value == null) {
            refill.remove(key);
        } else {
            refill.put(key, value);
        }
        t.put(REFILL, refill.isEmpty() ? null : refill);
    }

    private static @Nullable Long lastLooted(TileAccess t, @Nullable UUID player) {
        if (player != null && t.peek(REFILL).get(LOOTED) instanceof List<?> l) {
            for (Object o : l) {
                if (o instanceof Map<?, ?> entry && player.equals(TileAccess.uuid(entry.get(PLAYER)))) {
                    return entry.get(TIME) instanceof Number n ? n.longValue() : 0L;
                }
            }
        }
        return null;
    }

    // Records that a player looted or forgets it.
    private static boolean looted(TileAccess t, UUID player, boolean now) {
        boolean before = lastLooted(t, player) != null;
        if (before == now) {
            return before;
        }
        List<Object> entries = new ArrayList<>();
        if (t.peek(REFILL).get(LOOTED) instanceof List<?> l) {
            entries.addAll(l);
        }
        if (now) {
            Map<String, Object> entry = Nbt.compound();
            entry.put(PLAYER, TileAccess.ints(player));
            entry.put(TIME, System.currentTimeMillis());
            entries.add(entry);
        } else {
            entries.removeIf(o -> o instanceof Map<?, ?> e && player.equals(TileAccess.uuid(e.get(PLAYER))));
        }
        set(t, LOOTED, entries.isEmpty() ? null : entries);
        return before;
    }
}
