package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.entity.MagnetiteEntitySnapshot;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.world.KeyLootTable;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.spawner.SpawnRule;
import org.bukkit.block.spawner.SpawnerEntry;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EquipmentSlot;
import org.jspecify.annotations.Nullable;

/** Spawner entries in their saved form, shared by mob spawners and trial spawners. */
@SuppressWarnings({"deprecation", "removal"})
final class SpawnerEntries {

    // Vanilla names of the equipment slots of a spawner equipment table.
    private static final Map<EquipmentSlot, String> SLOT_NAMES = Map.of(
            EquipmentSlot.HAND, "mainhand", EquipmentSlot.OFF_HAND,
            "offhand", EquipmentSlot.FEET, "feet", EquipmentSlot.LEGS,
            "legs", EquipmentSlot.CHEST, "chest", EquipmentSlot.HEAD,
            "head", EquipmentSlot.BODY, "body", EquipmentSlot.SADDLE,
            "saddle");

    private SpawnerEntries() {
    }

    /** Returns the entity compound of a saved spawn, or null. */
    @SuppressWarnings("unchecked")
    static @Nullable Map<String, Object> entity(@Nullable Object spawnData) {
        return spawnData instanceof Map<?, ?> next && next.get("entity") instanceof Map<?, ?> e
                ? (Map<String, Object>) e : null;
    }

    /** Returns the entity type of a saved spawn, or null. */
    static @Nullable EntityType type(@Nullable Object spawnData) {
        Map<String, Object> entity = entity(spawnData);
        NamespacedKey key = entity != null && entity.get("id") instanceof String s ? NamespacedKey.fromString(s) : null;
        return key == null ? null : Registry.ENTITY_TYPE.get(key);
    }

    /** Returns the entity of a saved spawn, or null. */
    static @Nullable EntitySnapshot snapshot(@Nullable Object spawnData) {
        Map<String, Object> entity = entity(spawnData);
        return entity == null ? null : MagnetiteEntitySnapshot.fromTag(entity);
    }

    /** Returns a saved spawn of an entity type without more data, empty for none. */
    static Map<String, Object> bare(@Nullable EntityType type) {
        Preconditions.checkArgument(type != EntityType.UNKNOWN, "Can't spawn EntityType %s from mob spawners!", type);
        Map<String, Object> entity = Nbt.compound();
        if (type != null) {
            entity.put("id", type.getKey().toString());
        }
        Map<String, Object> out = Nbt.compound();
        out.put("entity", entity);
        return out;
    }

    /** Returns an entry with its weight in the saved form. */
    static Map<String, Object> weighted(Object data, int weight) {
        Map<String, Object> out = Nbt.compound();
        out.put("data", data);
        out.put("weight", weight);
        return out;
    }

    /** Returns a saved spawn of what a call was given, an entry or a snapshot. */
    static Map<String, Object> spawnData(Object given) {
        return given instanceof SpawnerEntry entry
                ? spawnData(entry.getSnapshot(), entry.getSpawnRule(), entry.getEquipment())
                : spawnData((EntitySnapshot) given, null, null);
    }

    // A spawner entry in its saved form.
    private static Map<String, Object> spawnData(EntitySnapshot snapshot, @Nullable SpawnRule rule,
            SpawnerEntry.@Nullable Equipment equipment) {
        Map<String, Object> entity;
        if (snapshot instanceof MagnetiteEntitySnapshot own) {
            entity = own.toTag();
        } else {
            entity = Nbt.compound();
            entity.put("id", snapshot.getEntityType().getKey().toString());
        }
        Map<String, Object> out = Nbt.compound();
        out.put("entity", entity);
        if (rule != null) {
            Map<String, Object> rules = Nbt.compound();
            rules.put("block_light_limit", lightTag(rule.getMinBlockLight(), rule.getMaxBlockLight()));
            rules.put("sky_light_limit", lightTag(rule.getMinSkyLight(), rule.getMaxSkyLight()));
            out.put("custom_spawn_rules", rules);
        }
        if (equipment != null) {
            Map<String, Object> table = Nbt.compound();
            table.put("loot_table", equipment.getEquipmentLootTable().getKey().toString());
            Map<String, Object> chances = Nbt.compound();
            equipment.getDropChances().forEach((slot, chance) -> {
                String name = SLOT_NAMES.get(slot);
                if (name != null && chance != null) {
                    chances.put(name, chance);
                }
            });
            if (!chances.isEmpty()) {
                table.put("slot_drop_chances", chances);
            }
            out.put("equipment", table);
        }
        return out;
    }

    /** Returns a saved entry list with what an add call was given at its end. */
    static List<Object> added(List<Object> entries, Object[] a) {
        if (a.length == 1) {
            Preconditions.checkArgument(a[0] != null, "Entry cannot be null");
            entries.add(weighted(spawnData(a[0]), ((SpawnerEntry) a[0]).getSpawnWeight()));
        } else {
            Preconditions.checkArgument(a[0] != null, "Snapshot cannot be null");
            entries.add(weighted(spawnData((EntitySnapshot) a[0], (SpawnRule) a[2], null), (Integer) a[1]));
        }
        return entries;
    }

    /** Returns entries in the saved form. */
    static List<Object> write(@Nullable Object entries) {
        Preconditions.checkArgument(entries != null, "Entries cannot be null");
        List<Object> out = new ArrayList<>();
        for (Object o : (Collection<?>) entries) {
            out.add(weighted(spawnData(o), ((SpawnerEntry) o).getSpawnWeight()));
        }
        return out;
    }

    /** Returns the entries of a saved list. */
    static List<SpawnerEntry> read(List<Object> saved) {
        List<SpawnerEntry> out = new ArrayList<>();
        for (Object o : saved) {
            if (o instanceof Map<?, ?> w && w.get("data") instanceof Map<?, ?> d) {
                EntitySnapshot snapshot = snapshot(d);
                if (snapshot != null) {
                    int weight = w.get("weight") instanceof Number num ? num.intValue() : 1;
                    out.add(new SpawnerEntry(snapshot, weight, rule(d.get("custom_spawn_rules")),
                            equipment(d.get("equipment"))));
                }
            }
        }
        return out;
    }

    // A light limit in its saved form, one number when both ends match.
    private static Object lightTag(int min, int max) {
        return min == max ? (Object) min : new ArrayList<Object>(List.of(min, max));
    }

    // The two ends of a saved light limit, every level when it is missing or unreadable.
    private static int[] lightRange(@Nullable Object tag) {
        if (tag instanceof Number v) {
            return new int[] {v.intValue(), v.intValue()};
        }
        if (tag instanceof List<?> l && l.size() == 2 && l.get(0) instanceof Number lo
                && l.get(1) instanceof Number hi) {
            return new int[] {lo.intValue(), hi.intValue()};
        }
        if (tag instanceof int[] arr && arr.length == 2) {
            return arr.clone();
        }
        if (tag instanceof Map<?, ?> m && m.get("min_inclusive") instanceof Number lo
                && m.get("max_inclusive") instanceof Number hi) {
            return new int[] {lo.intValue(), hi.intValue()};
        }
        return new int[] {0, 15};
    }

    private static @Nullable SpawnRule rule(@Nullable Object tag) {
        if (!(tag instanceof Map<?, ?> m)) {
            return null;
        }
        int[] block = lightRange(m.get("block_light_limit"));
        int[] sky = lightRange(m.get("sky_light_limit"));
        return new SpawnRule(block[0], block[1], sky[0], sky[1]);
    }

    private static SpawnerEntry.@Nullable Equipment equipment(@Nullable Object tag) {
        if (!(tag instanceof Map<?, ?> m) || !(m.get("loot_table") instanceof String table)) {
            return null;
        }
        NamespacedKey key = NamespacedKey.fromString(table);
        if (key == null) {
            return null;
        }
        Map<EquipmentSlot, Float> chances = new HashMap<>();
        Object saved = m.get("slot_drop_chances");
        for (Map.Entry<EquipmentSlot, String> slot : SLOT_NAMES.entrySet()) {
            Object chance = saved instanceof Map<?, ?> c ? c.get(slot.getValue()) : saved;
            if (chance instanceof Number num) {
                chances.put(slot.getKey(), num.floatValue());
            }
        }
        return new SpawnerEntry.Equipment(new KeyLootTable(key), chances);
    }
}
