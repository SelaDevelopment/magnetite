package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.world.KeyLootTable;
import java.util.ArrayList;
import java.util.Collection;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ThreadLocalRandom;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.spawner.SpawnRule;
import org.bukkit.block.spawner.SpawnerEntry;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The spawner methods of a spawner minecart over its saved keys, like CraftMinecartMobSpawner. */
final class ThingSpawner {

    private static final String KEY = "spawner";
    // Saved keys of the spawner numbers with their defaults, like BaseSpawner load.
    private static final Map<String, Integer> DEFAULTS = Map.of("Delay", 20, "MinSpawnDelay", 200,
            "MaxSpawnDelay", 800, "SpawnCount", 4, "MaxNearbyEntities", 6, "RequiredPlayerRange", 16,
            "SpawnRange", 4);
    private static final Map<String, EquipmentSlot> SLOTS = Map.of("mainhand", EquipmentSlot.HAND, "offhand",
            EquipmentSlot.OFF_HAND, "feet", EquipmentSlot.FEET, "legs", EquipmentSlot.LEGS, "chest",
            EquipmentSlot.CHEST, "head", EquipmentSlot.HEAD, "body", EquipmentSlot.BODY, "saddle",
            EquipmentSlot.SADDLE);

    private ThingSpawner() {
    }

    private static Map<String, Object> data(int id) {
        return ThingState.compound(id, KEY);
    }

    private static void store(int id, Map<String, Object> data) {
        ThingState.set(id, KEY, Nbt.encode(data));
    }

    private static int number(Map<String, Object> data, String key) {
        return data.get(key) instanceof Number n ? n.intValue() : DEFAULTS.get(key);
    }

    private static @Nullable Object setNumber(int id, String key, int value) {
        Map<String, Object> data = data(id);
        data.put(key, (short) value);
        store(id, data);
        return null;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> entityTag(Map<String, Object> data) {
        Map<String, Object> next = data.get("SpawnData") instanceof Map<?, ?> m ? (Map<String, Object>) m : null;
        if (next == null) {
            next = Nbt.compound();
            data.put("SpawnData", next);
        }
        Map<String, Object> entity = next.get("entity") instanceof Map<?, ?> m ? (Map<String, Object>) m : null;
        if (entity == null) {
            entity = Nbt.compound();
            next.put("entity", entity);
        }
        return entity;
    }

    static @Nullable Object answer(int id, Object proxy, String n, Object[] a) {
        Object arg = a.length > 0 ? a[0] : null;
        switch (n) {
            case "getDelay" -> {
                return number(data(id), "Delay");
            }
            case "setDelay" -> {
                return setNumber(id, "Delay", (Integer) arg);
            }
            case "getMinSpawnDelay" -> {
                return number(data(id), "MinSpawnDelay");
            }
            case "setMinSpawnDelay" -> {
                int v = (Integer) arg;
                ThingState.check(v <= number(data(id), "MaxSpawnDelay"),
                        "Minimum Spawn Delay must be less than or equal to Maximum Spawn Delay");
                return setNumber(id, "MinSpawnDelay", v);
            }
            case "getMaxSpawnDelay" -> {
                return number(data(id), "MaxSpawnDelay");
            }
            case "setMaxSpawnDelay" -> {
                int v = (Integer) arg;
                ThingState.check(v > 0, "Maximum Spawn Delay must be greater than 0.");
                ThingState.check(v >= number(data(id), "MinSpawnDelay"),
                        "Maximum Spawn Delay must be greater than or equal to Minimum Spawn Delay");
                return setNumber(id, "MaxSpawnDelay", v);
            }
            case "getSpawnCount" -> {
                return number(data(id), "SpawnCount");
            }
            case "setSpawnCount" -> {
                return setNumber(id, "SpawnCount", (Integer) arg);
            }
            case "getMaxNearbyEntities" -> {
                return number(data(id), "MaxNearbyEntities");
            }
            case "setMaxNearbyEntities" -> {
                return setNumber(id, "MaxNearbyEntities", (Integer) arg);
            }
            case "getRequiredPlayerRange" -> {
                return number(data(id), "RequiredPlayerRange");
            }
            case "setRequiredPlayerRange" -> {
                return setNumber(id, "RequiredPlayerRange", (Integer) arg);
            }
            case "getSpawnRange" -> {
                return number(data(id), "SpawnRange");
            }
            case "setSpawnRange" -> {
                return setNumber(id, "SpawnRange", (Integer) arg);
            }
            case "getSpawnedType" -> {
                Object type = entityTag(data(id)).get("id");
                NamespacedKey key = type instanceof String s ? NamespacedKey.fromString(s) : null;
                return key == null ? null : Registry.ENTITY_TYPE.get(key);
            }
            case "setSpawnedType" -> {
                Map<String, Object> data = data(id);
                if (arg == null) {
                    data.put("SpawnPotentials", new ArrayList<>());
                    Map<String, Object> next = Nbt.compound();
                    next.put("entity", Nbt.compound());
                    data.put("SpawnData", next);
                } else {
                    EntityType type = (EntityType) arg;
                    ThingState.check(type != EntityType.UNKNOWN, "Can't spawn EntityType " + type + " from mob spawners!");
                    entityTag(data).put("id", type.getKey().toString());
                }
                store(id, data);
                return null;
            }
            case "isActivated" -> {
                return activated(proxy, number(data(id), "RequiredPlayerRange"));
            }
            case "resetTimer" -> {
                resetTimer(id);
                return null;
            }
            case "setSpawnedItem" -> {
                setItem(id, (ItemStack) arg);
                return null;
            }
            default -> {
                return entries(id, n, arg, a);
            }
        }
    }

    // A player near enough to wake the spawner, like BaseSpawner isNearPlayer.
    private static boolean activated(Object proxy, int range) {
        Location at = ((Entity) proxy).getLocation();
        double x = at.getBlockX() + 0.5;
        double y = at.getBlockY() + 0.5;
        double z = at.getBlockZ() + 0.5;
        for (Player p : at.getWorld().getPlayers()) {
            if (p.getGameMode() == GameMode.SPECTATOR || p.isDead()) {
                continue;
            }
            Location l = p.getLocation();
            double dx = l.getX() - x;
            double dy = l.getY() - y;
            double dz = l.getZ() - z;
            if (dx * dx + dy * dy + dz * dz < (double) range * range) {
                return true;
            }
        }
        return false;
    }

    // A fresh delay and the next entry by weight, like BaseSpawner delay.
    @SuppressWarnings("unchecked")
    private static void resetTimer(int id) {
        Map<String, Object> data = data(id);
        int min = number(data, "MinSpawnDelay");
        int max = number(data, "MaxSpawnDelay");
        ThreadLocalRandom r = ThreadLocalRandom.current();
        data.put("Delay", (short) (max <= min ? min : min + r.nextInt(max - min)));
        List<?> potentials = data.get("SpawnPotentials") instanceof List<?> l ? l : List.of();
        int total = 0;
        for (Object o : potentials) {
            total += o instanceof Map<?, ?> w && w.get("weight") instanceof Number n ? n.intValue() : 1;
        }
        if (total > 0) {
            int pick = r.nextInt(total);
            for (Object o : potentials) {
                int weight = o instanceof Map<?, ?> w && w.get("weight") instanceof Number n ? n.intValue() : 1;
                pick -= weight;
                if (pick < 0 && o instanceof Map<?, ?> w && w.get("data") instanceof Map<?, ?> d) {
                    data.put("SpawnData", (Map<String, Object>) d);
                    break;
                }
            }
        }
        store(id, data);
    }

    private static void setItem(int id, @Nullable ItemStack item) {
        ThingState.check(item != null && !item.getType().isAir(), "spawners cannot spawn air");
        HostCall.Result r = HostCall.call(HostCall.SPAWNER, 0, new Wire.Writer().i32(2)
                .bytes(ItemCodec.encode(item)).toBytes());
        ThingState.check(r.ok(), "Could not save " + item);
        Map<String, Object> entity = Nbt.compound();
        entity.put("id", "minecraft:item");
        entity.put("Item", Nbt.decodeCompound(r.reader().bytes()));
        Map<String, Object> next = Nbt.compound();
        next.put("entity", entity);
        Map<String, Object> data = data(id);
        data.put("SpawnPotentials", new ArrayList<>());
        data.put("SpawnData", next);
        store(id, data);
    }

    @SuppressWarnings("unchecked")
    private static @Nullable Object entries(int id, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getSpawnedEntity" -> {
                Map<String, Object> data = data(id);
                return data.get("SpawnData") instanceof Map<?, ?> next && next.get("entity") instanceof Map<?, ?> e
                        ? MagnetiteEntitySnapshot.fromTag((Map<String, Object>) e) : null;
            }
            case "setSpawnedEntity" -> {
                Map<String, Object> data = data(id);
                data.put("SpawnPotentials", new ArrayList<>());
                if (arg instanceof SpawnerEntry entry) {
                    data.put("SpawnData", spawnData(entry.getSnapshot(), entry.getSpawnRule(), entry.getEquipment()));
                } else if (arg instanceof EntitySnapshot snapshot) {
                    data.put("SpawnData", spawnData(snapshot, null, null));
                } else {
                    Map<String, Object> next = Nbt.compound();
                    next.put("entity", Nbt.compound());
                    data.put("SpawnData", next);
                }
                store(id, data);
                return null;
            }
            case "addPotentialSpawn" -> {
                Map<String, Object> data = data(id);
                List<Object> list = new ArrayList<>(potentials(data));
                if (a.length == 1) {
                    SpawnerEntry entry = (SpawnerEntry) arg;
                    ThingState.check(entry != null, "Entry cannot be null");
                    list.add(weighted(spawnData(entry.getSnapshot(), entry.getSpawnRule(), entry.getEquipment()),
                            entry.getSpawnWeight()));
                } else {
                    ThingState.check(arg != null, "Snapshot cannot be null");
                    list.add(weighted(spawnData((EntitySnapshot) arg, (SpawnRule) a[2], null), (Integer) a[1]));
                }
                data.put("SpawnPotentials", list);
                store(id, data);
                return null;
            }
            case "setPotentialSpawns" -> {
                ThingState.check(arg != null, "Entries cannot be null");
                List<Object> list = new ArrayList<>();
                for (Object o : (Collection<?>) arg) {
                    SpawnerEntry entry = (SpawnerEntry) o;
                    list.add(weighted(spawnData(entry.getSnapshot(), entry.getSpawnRule(), entry.getEquipment()),
                            entry.getSpawnWeight()));
                }
                Map<String, Object> data = data(id);
                data.put("SpawnPotentials", list);
                store(id, data);
                return null;
            }
            case "getPotentialSpawns" -> {
                List<SpawnerEntry> out = new ArrayList<>();
                for (Object o : potentials(data(id))) {
                    if (o instanceof Map<?, ?> w && w.get("data") instanceof Map<?, ?> d
                            && d.get("entity") instanceof Map<?, ?> e) {
                        EntitySnapshot snapshot = MagnetiteEntitySnapshot.fromTag((Map<String, Object>) e);
                        if (snapshot != null) {
                            int weight = w.get("weight") instanceof Number num ? num.intValue() : 1;
                            out.add(new SpawnerEntry(snapshot, weight, rule(d.get("custom_spawn_rules")),
                                    equipment(d.get("equipment"))));
                        }
                    }
                }
                return out;
            }
            default -> {
                return ThingState.SKIP;
            }
        }
    }

    private static List<?> potentials(Map<String, Object> data) {
        return data.get("SpawnPotentials") instanceof List<?> l ? l : List.of();
    }

    private static Map<String, Object> weighted(Map<String, Object> spawnData, int weight) {
        Map<String, Object> out = Nbt.compound();
        out.put("data", spawnData);
        out.put("weight", weight);
        return out;
    }

    // A spawner entry in its saved form, the entity with its rules and equipment.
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
            rules.put("block_light_limit", light(rule.getMinBlockLight(), rule.getMaxBlockLight()));
            rules.put("sky_light_limit", light(rule.getMinSkyLight(), rule.getMaxSkyLight()));
            out.put("custom_spawn_rules", rules);
        }
        if (equipment != null) {
            Map<String, Object> table = Nbt.compound();
            table.put("loot_table", equipment.getEquipmentLootTable().getKey().toString());
            Map<String, Object> chances = Nbt.compound();
            for (Map.Entry<String, EquipmentSlot> e : SLOTS.entrySet()) {
                Float chance = equipment.getDropChances().get(e.getValue());
                if (chance != null) {
                    chances.put(e.getKey(), chance);
                }
            }
            if (!chances.isEmpty()) {
                table.put("slot_drop_chances", chances);
            }
            out.put("equipment", table);
        }
        return out;
    }

    // A light limit in its saved form, one number when both ends match.
    private static Object light(int min, int max) {
        return min == max ? (Object) min : new ArrayList<Object>(List.of(min, max));
    }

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
        Map<EquipmentSlot, Float> chances = new EnumMap<>(EquipmentSlot.class);
        if (m.get("slot_drop_chances") instanceof Map<?, ?> c) {
            for (Map.Entry<String, EquipmentSlot> e : SLOTS.entrySet()) {
                if (c.get(e.getKey()) instanceof Number v) {
                    chances.put(e.getValue(), v.floatValue());
                }
            }
        }
        return new SpawnerEntry.Equipment(new KeyLootTable(key), chances);
    }
}
