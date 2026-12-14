package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.TileInventories;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.Map;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The CreatureSpawner methods over the saved spawner keys. */
@SuppressWarnings({"deprecation", "removal"})
final class SpawnerCode implements TileCode {

    private static final String NEXT = "SpawnData";
    private static final String POTENTIALS = "SpawnPotentials";
    private static final String RANGE = "RequiredPlayerRange";
    private static final int CHECK_PLAYERS = 0;
    private static final int RESET_TIMER = 1;

    // Saved keys of the spawner numbers with their defaults.
    private static final Map<String, Integer> DEFAULTS = Map.of("Delay", 20, "MinSpawnDelay", 200,
            "MaxSpawnDelay", 800, "SpawnCount", 4, "MaxNearbyEntities", 6, RANGE, 16, "SpawnRange", 4);

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        // Every number has a getter and a setter named after its saved key.
        if (name.length() > 3 && DEFAULTS.containsKey(name.substring(3))) {
            String key = name.substring(3);
            if (name.startsWith("get")) {
                return number(t, key);
            }
            t.put(key, (short) check(t, key, (Integer) a[0]));
            return null;
        }
        switch (name) {
            case "getSpawnedType" -> {
                return SpawnerEntries.type(t.data().get(NEXT));
            }
            case "setSpawnedType" -> {
                setType(t, (EntityType) a[0]);
                return null;
            }
            case "getCreatureTypeName" -> {
                EntityType type = SpawnerEntries.type(t.data().get(NEXT));
                return type == null ? null : type.getName();
            }
            case "setCreatureTypeByName" -> {
                setType(t, a[0] == null ? null : EntityType.fromName((String) a[0]));
                return null;
            }
            case "getSpawnedEntity" -> {
                return SpawnerEntries.snapshot(t.data().get(NEXT));
            }
            case "setSpawnedEntity" -> {
                only(t, a[0] == null ? SpawnerEntries.bare(null) : SpawnerEntries.spawnData(a[0]));
                return null;
            }
            case "addPotentialSpawn" -> {
                t.put(POTENTIALS, SpawnerEntries.added(t.list(POTENTIALS), a));
                return null;
            }
            case "setPotentialSpawns" -> {
                t.put(POTENTIALS, SpawnerEntries.write(a[0]));
                return null;
            }
            case "getPotentialSpawns" -> {
                return SpawnerEntries.read(t.list(POTENTIALS));
            }
            case "isActivated" -> {
                t.requirePlaced();
                t.requireLive();
                HostCall.Result r = HostCall.call(HostCall.SPAWNER, t.live(), at(t, CHECK_PLAYERS)
                        .i32(number(t, RANGE)).toBytes());
                return r.ok() && r.reader().i32() != 0;
            }
            case "resetTimer" -> {
                t.requirePlaced();
                t.requireLive();
                HostCall.Result r = HostCall.call(HostCall.SPAWNER, t.live(), at(t, RESET_TIMER)
                        .bytes(Nbt.encode(t.data())).toBytes());
                if (r.ok()) {
                    Map<String, Object> reset = Nbt.decodeCompound(r.reader().bytes());
                    t.data().clear();
                    t.data().putAll(reset);
                    t.changed();
                }
                return null;
            }
            case "setSpawnedItem" -> {
                ItemStack item = (ItemStack) a[0];
                Preconditions.checkArgument(item != null && !item.getType().isAir(), "spawners cannot spawn air");
                Map<String, Object> next = SpawnerEntries.bare(EntityType.ITEM);
                Preconditions.checkNotNull(SpawnerEntries.entity(next)).put("Item", TileInventories.tag(item));
                only(t, next);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static Wire.Writer at(TileAccess t, int sub) {
        return new Wire.Writer().i32(sub).i32(t.x()).i32(t.y()).i32(t.z());
    }

    private static int number(TileAccess t, String key) {
        return t.number(key, DEFAULTS.get(key).intValue());
    }

    private static int check(TileAccess t, String key, int value) {
        if (key.equals("MinSpawnDelay")) {
            Preconditions.checkArgument(value <= number(t, "MaxSpawnDelay"),
                    "Minimum Spawn Delay must be less than or equal to Maximum Spawn Delay");
        } else if (key.equals("MaxSpawnDelay")) {
            Preconditions.checkArgument(value > 0, "Maximum Spawn Delay must be greater than 0.");
            Preconditions.checkArgument(value >= number(t, "MinSpawnDelay"),
                    "Maximum Spawn Delay must be greater than or equal to Minimum Spawn Delay");
        }
        return value;
    }

    private static void setType(TileAccess t, @Nullable EntityType type) {
        Map<String, Object> entity = SpawnerEntries.entity(t.data().get(NEXT));
        if (type == null || entity == null) {
            t.put(NEXT, SpawnerEntries.bare(type));
            if (type == null) {
                t.put(POTENTIALS, new ArrayList<>());
            }
            return;
        }
        entity.put("id", String.valueOf(Preconditions.checkNotNull(
                SpawnerEntries.entity(SpawnerEntries.bare(type))).get("id")));
        t.changed();
    }

    // Potentials go first so a new delay never replaces the entry.
    private static void only(TileAccess t, Map<String, Object> next) {
        t.put(POTENTIALS, new ArrayList<>());
        t.put(NEXT, next);
    }
}
