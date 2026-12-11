package dev.magnetite.bridge.world;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.Unimplemented;
import dev.magnetite.bridge.server.Text;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import net.kyori.adventure.text.Component;
import org.bukkit.DyeColor;
import org.bukkit.block.sign.Side;
import org.bukkit.block.sign.SignSide;
import org.bukkit.persistence.PersistentDataContainer;
import org.jspecify.annotations.Nullable;

/** Block entity data of a state, read on first use and written back by update. */
@SuppressWarnings({"deprecation", "removal"})
final class TileStates {

    // Key of the plugin data in saved block entity data, the same as on Paper.
    private static final String PUBLIC_VALUES = "PublicBukkitValues";

    private final int world;
    private final int[] at;
    private final boolean sign;
    private final boolean furnace;
    private final boolean spawner;
    private @Nullable String kind;
    private Map<String, Object> data = Nbt.compound();
    private Map<String, Object> original = Nbt.compound();
    private boolean loaded;
    private boolean dirty;
    private boolean replace;
    private @Nullable MagnetitePersistentDataContainer container;

    TileStates(int world, int x, int y, int z, String block) {
        this.world = world;
        this.at = new int[] {x, y, z};
        this.sign = block.endsWith("_sign");
        this.furnace = block.equals("furnace") || block.equals("blast_furnace") || block.equals("smoker");
        this.spawner = block.equals("spawner");
    }

    /** Tells whether the block has a block entity this class knows. */
    boolean known() {
        return sign || furnace || spawner;
    }

    private void load() {
        if (loaded) {
            return;
        }
        loaded = true;
        HostCall.Result r = HostCall.call(HostCall.BLOCK_ENTITY_GET, world,
                new Wire.Writer().i32(at[0]).i32(at[1]).i32(at[2]).toBytes());
        if (r.ok()) {
            Wire.Reader in = r.reader();
            kind = in.text();
            data = Nbt.decodeCompound(in.bytes());
            original = Nbt.decodeCompound(Nbt.encode(data));
        }
    }

    // Copies the fields the plugin changed onto the current data, leaving the rest as Rust has it.
    @SuppressWarnings("unchecked")
    private static void merge(Map<String, Object> fresh, Map<String, Object> before, Map<String, Object> edited) {
        for (Map.Entry<String, Object> e : edited.entrySet()) {
            Object was = before.get(e.getKey());
            if (Objects.deepEquals(was, e.getValue())) {
                continue;
            }
            if (e.getValue() instanceof Map<?, ?> m && fresh.get(e.getKey()) instanceof Map<?, ?> f) {
                merge((Map<String, Object>) f, was instanceof Map<?, ?> w ? (Map<String, Object>) w : Nbt.compound(),
                        (Map<String, Object>) m);
            } else {
                fresh.put(e.getKey(), e.getValue());
            }
        }
    }

    /** Writes changed data back to the block entity. */
    void flush() {
        if (!dirty || kind == null) {
            return;
        }
        Map<String, Object> out = data;
        // A state copied to another block writes its data whole there, like Paper.
        HostCall.Result r = replace ? new HostCall.Result(-1, new byte[0])
                : HostCall.call(HostCall.BLOCK_ENTITY_GET, world,
                        new Wire.Writer().i32(at[0]).i32(at[1]).i32(at[2]).toBytes());
        if (r.ok()) {
            Wire.Reader in = r.reader();
            in.text();
            out = Nbt.decodeCompound(in.bytes());
            merge(out, original, data);
        }
        HostCall.call(HostCall.BLOCK_ENTITY_SET, world,
                new Wire.Writer().i32(at[0]).i32(at[1]).i32(at[2]).text(kind).bytes(Nbt.encode(out)).toBytes());
        original = Nbt.decodeCompound(Nbt.encode(data));
        dirty = false;
        replace = false;
    }

    /** Copies the loaded data so a copy of the state keeps its own changes. */
    void copyInto(TileStates to) {
        load();
        to.loaded = true;
        to.kind = kind;
        to.data = Nbt.decodeCompound(Nbt.encode(data));
        to.original = Nbt.decodeCompound(Nbt.encode(original));
    }

    /** Copies the data to a state of another block, whose update then writes all of it. */
    void copyMoved(TileStates to) {
        copyInto(to);
        to.replace = true;
        to.dirty = to.kind != null;
    }

    /** Reads the block entity data now, so the state holds it like a Paper snapshot. */
    void capture() {
        load();
    }

    /** Returns the block entity data, read on first use, for callers that change it. */
    Map<String, Object> data() {
        load();
        return data;
    }

    /** Marks the data changed, so the next update writes it. */
    void changed() {
        dirty = true;
    }

    /** Returns the block entity type of the snapshot, read when first needed. */
    @Nullable String kind(boolean placed, @Nullable String fallback) {
        if (placed) {
            load();
        } else if (!loaded) {
            loaded = true;
            kind = fallback;
        }
        return kind;
    }

    /** Returns the snapshot data with the changes plugins made, as network NBT. */
    byte[] encoded() {
        return Nbt.encode(data);
    }

    /** Takes the data read with a block entity list, so no host call is needed. */
    void preload(String type, byte[] nbt) {
        loaded = true;
        kind = type;
        data = Nbt.decodeCompound(nbt);
        original = Nbt.decodeCompound(nbt);
    }

    /** Returns the plugin data of the block entity, saved in its PublicBukkitValues like Paper. */
    @SuppressWarnings("unchecked")
    PersistentDataContainer container() {
        load();
        MagnetitePersistentDataContainer pdc = container;
        if (pdc == null) {
            Object saved = data.get(PUBLIC_VALUES);
            MagnetitePersistentDataContainer fresh = saved instanceof Map<?, ?> m
                    ? MagnetitePersistentDataContainer.fromNbt((Map<String, Object>) m)
                    : new MagnetitePersistentDataContainer();
            fresh.onChange(() -> {
                Map<String, Object> nbt = fresh.toNbt();
                if (nbt.isEmpty()) {
                    data.remove(PUBLIC_VALUES);
                } else {
                    data.put(PUBLIC_VALUES, nbt);
                }
                dirty = true;
            });
            container = fresh;
            pdc = fresh;
        }
        return pdc;
    }

    @SuppressWarnings("unchecked")
    private Map<String, Object> side(Side side) {
        String key = side == Side.FRONT ? "front_text" : "back_text";
        Object text = data.get(key);
        if (!(text instanceof Map<?, ?>)) {
            Map<String, Object> fresh = Nbt.compound();
            data.put(key, fresh);
            return fresh;
        }
        return (Map<String, Object>) text;
    }

    // A component as saved text, a string for plain text and the JSON structure otherwise.
    static Object toTag(Component c) {
        JsonElement json = JsonParser.parseString(Text.toJson(c));
        if (json instanceof JsonPrimitive p && p.isString()) {
            return p.getAsString();
        }
        if (json instanceof JsonObject o && o.size() == 1 && o.has("text")) {
            return o.get("text").getAsString();
        }
        return fromJson(json);
    }

    private static Object fromJson(JsonElement e) {
        if (e instanceof JsonObject o) {
            Map<String, Object> out = Nbt.compound();
            o.entrySet().forEach(en -> out.put(en.getKey(), fromJson(en.getValue())));
            return out;
        }
        if (e instanceof JsonArray a) {
            List<Object> out = new ArrayList<>();
            a.forEach(x -> out.add(fromJson(x)));
            return out;
        }
        JsonPrimitive p = e.getAsJsonPrimitive();
        if (p.isBoolean()) {
            return (byte) (p.getAsBoolean() ? 1 : 0);
        }
        if (p.isNumber()) {
            return p.getAsDouble();
        }
        return p.getAsString();
    }

    private static JsonElement toJson(Object tag) {
        if (tag instanceof Map<?, ?> m) {
            JsonObject o = new JsonObject();
            m.forEach((k, v) -> o.add((String) k, toJson(v)));
            return o;
        }
        if (tag instanceof List<?> l) {
            JsonArray a = new JsonArray();
            l.forEach(x -> a.add(toJson(x)));
            return a;
        }
        if (tag instanceof Number n) {
            return new JsonPrimitive(n);
        }
        return new JsonPrimitive(String.valueOf(tag));
    }

    static Component fromTag(@Nullable Object tag) {
        if (tag == null) {
            return Component.empty();
        }
        if (tag instanceof String s) {
            return Component.text(s);
        }
        return Text.fromJson(toJson(tag).toString());
    }

    @SuppressWarnings("unchecked")
    private Component line(Side side, int i) {
        check(i);
        Object messages = side(side).get("messages");
        return messages instanceof List<?> l && i < l.size() ? fromTag(l.get(i)) : Component.empty();
    }

    @SuppressWarnings("unchecked")
    private void setLine(Side side, int i, Component c) {
        check(i);
        Map<String, Object> s = side(side);
        List<Object> messages = s.get("messages") instanceof List<?> l ? new ArrayList<>(l) : new ArrayList<>();
        while (messages.size() < 4) {
            messages.add("");
        }
        messages.set(i, toTag(c));
        s.put("messages", messages);
        dirty = true;
    }

    private static void check(int i) {
        if (i < 0 || i > 3) {
            throw new IndexOutOfBoundsException("Line index " + i);
        }
    }

    private static DyeColor color(@Nullable Object tag) {
        try {
            return tag == null ? DyeColor.BLACK : DyeColor.valueOf(String.valueOf(tag).toUpperCase());
        } catch (IllegalArgumentException e) {
            return DyeColor.BLACK;
        }
    }

    private SignSide view(Side side) {
        TileStates self = this;
        return (SignSide) Proxy.newProxyInstance(SignSide.class.getClassLoader(), new Class<?>[] {SignSide.class},
                (p, m, a) -> self.sideCall(side, m, a == null ? new Object[0] : a, p));
    }

    private @Nullable Object sideCall(Side side, Method m, Object[] a, Object proxy) throws Throwable {
        load();
        switch (m.getName()) {
            case "lines" -> {
                List<Component> out = new ArrayList<>();
                for (int i = 0; i < 4; i++) {
                    out.add(line(side, i));
                }
                return out;
            }
            case "line" -> {
                if (a.length == 1) {
                    return line(side, (Integer) a[0]);
                }
                setLine(side, (Integer) a[0], (Component) a[1]);
                return null;
            }
            case "getLines" -> {
                String[] out = new String[4];
                for (int i = 0; i < 4; i++) {
                    out[i] = Text.toLegacy(line(side, i));
                }
                return out;
            }
            case "getLine" -> {
                return Text.toLegacy(line(side, (Integer) a[0]));
            }
            case "setLine" -> {
                setLine(side, (Integer) a[0], Text.fromLegacy((String) a[1]));
                return null;
            }
            case "isGlowingText" -> {
                return Byte.valueOf((byte) 1).equals(side(side).get("has_glowing_text"));
            }
            case "setGlowingText" -> {
                side(side).put("has_glowing_text", (byte) ((Boolean) a[0] ? 1 : 0));
                dirty = true;
                return null;
            }
            case "getColor" -> {
                return color(side(side).get("color"));
            }
            case "setColor" -> {
                side(side).put("color", ((DyeColor) a[0]).name().toLowerCase());
                dirty = true;
                return null;
            }
            case "hashCode" -> {
                return System.identityHashCode(proxy);
            }
            case "equals" -> {
                return proxy == a[0];
            }
            case "toString" -> {
                return "SignSide{" + side + "}";
            }
            default -> throw Unimplemented.of("SignSide." + m.getName());
        }
    }

    /** Answers a sign or furnace method of a block state. */
    @Nullable Object handle(Method method, Object[] a) throws Throwable {
        String n = method.getName();
        if (sign) {
            Object r = signCall(n, a);
            if (r != UNHANDLED) {
                return r;
            }
        }
        if (furnace) {
            Object r = furnaceCall(n, a);
            if (r != UNHANDLED) {
                return r;
            }
        }
        if (spawner) {
            Object r = spawnerCall(n, a);
            if (r != UNHANDLED) {
                return r;
            }
        }
        return UNHANDLED;
    }

    /** Marker for calls this class does not answer. */
    static final Object UNHANDLED = new Object();

    private @Nullable Object signCall(String n, Object[] a) throws Throwable {
        load();
        switch (n) {
            case "getSide" -> {
                return view((Side) a[0]);
            }
            case "lines", "line", "getLines", "getLine", "setLine", "isGlowingText", "setGlowingText", "getColor",
                    "setColor" -> {
                Method m = null;
                for (Method candidate : SignSide.class.getMethods()) {
                    if (candidate.getName().equals(n) && candidate.getParameterCount() == a.length) {
                        m = candidate;
                        break;
                    }
                }
                return sideCall(Side.FRONT, Objects.requireNonNull(m), a, this);
            }
            case "isWaxed" -> {
                return Byte.valueOf((byte) 1).equals(data.get("is_waxed"));
            }
            case "setWaxed" -> {
                data.put("is_waxed", (byte) ((Boolean) a[0] ? 1 : 0));
                dirty = true;
                return null;
            }
            case "isEditable" -> {
                return !Byte.valueOf((byte) 1).equals(data.get("is_waxed"));
            }
            case "setEditable" -> {
                data.put("is_waxed", (byte) ((Boolean) a[0] ? 0 : 1));
                dirty = true;
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    private static short num(@Nullable Object tag) {
        return tag instanceof Number n ? n.shortValue() : 0;
    }

    private @Nullable Object furnaceCall(String n, Object[] a) {
        load();
        switch (n) {
            case "getBurnTime" -> {
                return num(data.get("lit_time_remaining"));
            }
            case "setBurnTime" -> {
                data.put("lit_time_remaining", (int) (Short) a[0]);
                dirty = true;
                return null;
            }
            case "getCookTime" -> {
                return num(data.get("cooking_time_spent"));
            }
            case "setCookTime" -> {
                data.put("cooking_time_spent", (int) (Short) a[0]);
                dirty = true;
                return null;
            }
            case "getCookTimeTotal" -> {
                return (int) num(data.get("cooking_total_time"));
            }
            case "setCookTimeTotal" -> {
                data.put("cooking_total_time", a[0]);
                dirty = true;
                return null;
            }
            case "getCookSpeedMultiplier" -> {
                return data.get("speed_multiplier") instanceof Number s ? s.doubleValue() : 1.0;
            }
            case "setCookSpeedMultiplier" -> {
                data.put("speed_multiplier", ((Double) a[0]).floatValue());
                dirty = true;
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }
    // Saved keys of the spawner numbers with their defaults, like BaseSpawner load.
    private static final Map<String, Integer> SPAWNER_DEFAULTS = Map.of("Delay", 20, "MinSpawnDelay", 200,
            "MaxSpawnDelay", 800, "SpawnCount", 4, "MaxNearbyEntities", 6, "RequiredPlayerRange", 16,
            "SpawnRange", 4);

    private int spawnerInt(String key) {
        return data.get(key) instanceof Number n ? n.intValue() : SPAWNER_DEFAULTS.get(key);
    }

    private void setSpawnerInt(String key, int value) {
        data.put(key, (short) value);
        dirty = true;
    }

    // The entity compound of the next spawn, made when missing like getOrCreateNextSpawnData.
    @SuppressWarnings("unchecked")
    private Map<String, Object> spawnEntity() {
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

    // The CreatureSpawner methods over the saved spawner keys, like CraftCreatureSpawner.
    private @Nullable Object spawnerCall(String n, Object[] a) {
        load();
        switch (n) {
            case "getSpawnedType" -> {
                Object id = data.get("SpawnData") instanceof Map<?, ?> next && next.get("entity") instanceof Map<?, ?> e
                        ? e.get("id") : null;
                org.bukkit.NamespacedKey key = id instanceof String s ? org.bukkit.NamespacedKey.fromString(s) : null;
                return key == null ? null : org.bukkit.Registry.ENTITY_TYPE.get(key);
            }
            case "setSpawnedType" -> {
                org.bukkit.entity.EntityType type = (org.bukkit.entity.EntityType) a[0];
                if (type == null) {
                    data.put("SpawnPotentials", new ArrayList<>());
                    Map<String, Object> next = Nbt.compound();
                    next.put("entity", Nbt.compound());
                    data.put("SpawnData", next);
                } else {
                    if (type == org.bukkit.entity.EntityType.UNKNOWN) {
                        throw new IllegalArgumentException("Can't spawn EntityType " + type + " from mob spawners!");
                    }
                    spawnEntity().put("id", type.getKey().toString());
                }
                dirty = true;
                return null;
            }
            case "getDelay" -> {
                return spawnerInt("Delay");
            }
            case "setDelay" -> {
                setSpawnerInt("Delay", (Integer) a[0]);
                return null;
            }
            case "getMinSpawnDelay" -> {
                return spawnerInt("MinSpawnDelay");
            }
            case "setMinSpawnDelay" -> {
                int v = (Integer) a[0];
                if (v > spawnerInt("MaxSpawnDelay")) {
                    throw new IllegalArgumentException(
                            "Minimum Spawn Delay must be less than or equal to Maximum Spawn Delay");
                }
                setSpawnerInt("MinSpawnDelay", v);
                return null;
            }
            case "getMaxSpawnDelay" -> {
                return spawnerInt("MaxSpawnDelay");
            }
            case "setMaxSpawnDelay" -> {
                int v = (Integer) a[0];
                if (v <= 0) {
                    throw new IllegalArgumentException("Maximum Spawn Delay must be greater than 0.");
                }
                if (v < spawnerInt("MinSpawnDelay")) {
                    throw new IllegalArgumentException(
                            "Maximum Spawn Delay must be greater than or equal to Minimum Spawn Delay");
                }
                setSpawnerInt("MaxSpawnDelay", v);
                return null;
            }
            case "getSpawnCount" -> {
                return spawnerInt("SpawnCount");
            }
            case "setSpawnCount" -> {
                setSpawnerInt("SpawnCount", (Integer) a[0]);
                return null;
            }
            case "getMaxNearbyEntities" -> {
                return spawnerInt("MaxNearbyEntities");
            }
            case "setMaxNearbyEntities" -> {
                setSpawnerInt("MaxNearbyEntities", (Integer) a[0]);
                return null;
            }
            case "getRequiredPlayerRange" -> {
                return spawnerInt("RequiredPlayerRange");
            }
            case "setRequiredPlayerRange" -> {
                setSpawnerInt("RequiredPlayerRange", (Integer) a[0]);
                return null;
            }
            case "getSpawnRange" -> {
                return spawnerInt("SpawnRange");
            }
            case "setSpawnRange" -> {
                setSpawnerInt("SpawnRange", (Integer) a[0]);
                return null;
            }
            case "getCreatureTypeName" -> {
                Object type = spawnerCall("getSpawnedType", a);
                return type instanceof org.bukkit.entity.EntityType t ? t.getName() : null;
            }
            case "setCreatureTypeByName" -> {
                org.bukkit.entity.EntityType type = a[0] == null ? null
                        : org.bukkit.entity.EntityType.fromName((String) a[0]);
                return spawnerCall("setSpawnedType", new Object[] {type});
            }
            default -> {
                return spawnerEntries(n, a);
            }
        }
    }

    // Vanilla names of the equipment slots of a spawner equipment table.
    private static final Map<org.bukkit.inventory.EquipmentSlot, String> SLOT_NAMES = Map.of(
            org.bukkit.inventory.EquipmentSlot.HAND, "mainhand", org.bukkit.inventory.EquipmentSlot.OFF_HAND,
            "offhand", org.bukkit.inventory.EquipmentSlot.FEET, "feet", org.bukkit.inventory.EquipmentSlot.LEGS,
            "legs", org.bukkit.inventory.EquipmentSlot.CHEST, "chest", org.bukkit.inventory.EquipmentSlot.HEAD,
            "head", org.bukkit.inventory.EquipmentSlot.BODY, "body", org.bukkit.inventory.EquipmentSlot.SADDLE,
            "saddle");

    // The spawner calls over entries, the timer and the player check, like CraftCreatureSpawner.
    @SuppressWarnings("unchecked")
    private @Nullable Object spawnerEntries(String n, Object[] a) {
        switch (n) {
            case "getSpawnedEntity" -> {
                return data.get("SpawnData") instanceof Map<?, ?> next && next.get("entity") instanceof Map<?, ?> e
                        ? dev.magnetite.bridge.entity.MagnetiteEntitySnapshot.fromTag((Map<String, Object>) e)
                        : null;
            }
            case "setSpawnedEntity" -> {
                // Potentials go first so a new delay never replaces the entry, like Paper.
                data.put("SpawnPotentials", new ArrayList<>());
                if (a[0] instanceof org.bukkit.block.spawner.SpawnerEntry entry) {
                    data.put("SpawnData", spawnData(entry.getSnapshot(), entry.getSpawnRule(), entry.getEquipment()));
                } else if (a[0] instanceof org.bukkit.entity.EntitySnapshot snapshot) {
                    data.put("SpawnData", spawnData(snapshot, null, null));
                } else {
                    Map<String, Object> next = Nbt.compound();
                    next.put("entity", Nbt.compound());
                    data.put("SpawnData", next);
                }
                dirty = true;
                return null;
            }
            case "addPotentialSpawn" -> {
                List<Object> list = new ArrayList<>(potentials());
                if (a.length == 1) {
                    org.bukkit.block.spawner.SpawnerEntry entry = (org.bukkit.block.spawner.SpawnerEntry) a[0];
                    if (entry == null) {
                        throw new IllegalArgumentException("Entry cannot be null");
                    }
                    list.add(weighted(spawnData(entry.getSnapshot(), entry.getSpawnRule(), entry.getEquipment()),
                            entry.getSpawnWeight()));
                } else {
                    if (a[0] == null) {
                        throw new IllegalArgumentException("Snapshot cannot be null");
                    }
                    list.add(weighted(spawnData((org.bukkit.entity.EntitySnapshot) a[0],
                            (org.bukkit.block.spawner.SpawnRule) a[2], null), (Integer) a[1]));
                }
                data.put("SpawnPotentials", list);
                dirty = true;
                return null;
            }
            case "setPotentialSpawns" -> {
                if (a[0] == null) {
                    throw new IllegalArgumentException("Entries cannot be null");
                }
                List<Object> list = new ArrayList<>();
                for (Object o : (java.util.Collection<?>) a[0]) {
                    org.bukkit.block.spawner.SpawnerEntry entry = (org.bukkit.block.spawner.SpawnerEntry) o;
                    list.add(weighted(spawnData(entry.getSnapshot(), entry.getSpawnRule(), entry.getEquipment()),
                            entry.getSpawnWeight()));
                }
                data.put("SpawnPotentials", list);
                dirty = true;
                return null;
            }
            case "getPotentialSpawns" -> {
                List<org.bukkit.block.spawner.SpawnerEntry> out = new ArrayList<>();
                for (Object o : potentials()) {
                    if (o instanceof Map<?, ?> w && w.get("data") instanceof Map<?, ?> d
                            && d.get("entity") instanceof Map<?, ?> e) {
                        org.bukkit.entity.EntitySnapshot snapshot =
                                dev.magnetite.bridge.entity.MagnetiteEntitySnapshot.fromTag((Map<String, Object>) e);
                        if (snapshot != null) {
                            int weight = w.get("weight") instanceof Number num ? num.intValue() : 1;
                            out.add(new org.bukkit.block.spawner.SpawnerEntry(snapshot, weight,
                                    rule(d.get("custom_spawn_rules")), equipment(d.get("equipment"))));
                        }
                    }
                }
                return out;
            }
            case "isActivated" -> {
                HostCall.Result r = HostCall.call(HostCall.SPAWNER, world, new Wire.Writer().i32(0)
                        .i32(at[0]).i32(at[1]).i32(at[2]).i32(spawnerInt("RequiredPlayerRange")).toBytes());
                return r.ok() && r.reader().i32() != 0;
            }
            case "resetTimer" -> {
                HostCall.Result r = HostCall.call(HostCall.SPAWNER, world, new Wire.Writer().i32(1)
                        .i32(at[0]).i32(at[1]).i32(at[2]).bytes(Nbt.encode(data)).toBytes());
                if (r.ok()) {
                    data = Nbt.decodeCompound(r.reader().bytes());
                    dirty = true;
                }
                return null;
            }
            case "setSpawnedItem" -> {
                org.bukkit.inventory.ItemStack item = (org.bukkit.inventory.ItemStack) a[0];
                if (item == null || item.getType().isAir()) {
                    throw new IllegalArgumentException("spawners cannot spawn air");
                }
                HostCall.Result r = HostCall.call(HostCall.SPAWNER, world, new Wire.Writer().i32(2)
                        .bytes(dev.magnetite.bridge.inventory.ItemCodec.encode(item)).toBytes());
                if (!r.ok()) {
                    throw new IllegalArgumentException("Could not save " + item);
                }
                Map<String, Object> entity = Nbt.compound();
                entity.put("id", "minecraft:item");
                entity.put("Item", Nbt.decodeCompound(r.reader().bytes()));
                Map<String, Object> next = Nbt.compound();
                next.put("entity", entity);
                data.put("SpawnPotentials", new ArrayList<>());
                data.put("SpawnData", next);
                dirty = true;
                return null;
            }
            default -> {
                return UNHANDLED;
            }
        }
    }

    private List<?> potentials() {
        return data.get("SpawnPotentials") instanceof List<?> l ? l : List.of();
    }

    private static Map<String, Object> weighted(Map<String, Object> spawnData, int weight) {
        Map<String, Object> out = Nbt.compound();
        out.put("data", spawnData);
        out.put("weight", weight);
        return out;
    }

    // A spawner entry in its saved form, like the SpawnData Paper builds from a snapshot.
    private static Map<String, Object> spawnData(org.bukkit.entity.EntitySnapshot snapshot,
            org.bukkit.block.spawner.@Nullable SpawnRule rule,
            org.bukkit.block.spawner.SpawnerEntry.@Nullable Equipment equipment) {
        Map<String, Object> entity;
        if (snapshot instanceof dev.magnetite.bridge.entity.MagnetiteEntitySnapshot own) {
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

    // A light limit in its saved form, one number when both ends match like the interval codec.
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

    private static org.bukkit.block.spawner.@Nullable SpawnRule rule(@Nullable Object tag) {
        if (!(tag instanceof Map<?, ?> m)) {
            return null;
        }
        int[] block = lightRange(m.get("block_light_limit"));
        int[] sky = lightRange(m.get("sky_light_limit"));
        return new org.bukkit.block.spawner.SpawnRule(block[0], block[1], sky[0], sky[1]);
    }

    private static org.bukkit.block.spawner.SpawnerEntry.@Nullable Equipment equipment(@Nullable Object tag) {
        if (!(tag instanceof Map<?, ?> m) || !(m.get("loot_table") instanceof String table)) {
            return null;
        }
        org.bukkit.NamespacedKey key = org.bukkit.NamespacedKey.fromString(table);
        if (key == null) {
            return null;
        }
        Map<org.bukkit.inventory.EquipmentSlot, Float> chances = new java.util.HashMap<>();
        Object saved = m.get("slot_drop_chances");
        for (Map.Entry<org.bukkit.inventory.EquipmentSlot, String> slot : SLOT_NAMES.entrySet()) {
            Object chance = saved instanceof Map<?, ?> c ? c.get(slot.getValue()) : saved;
            if (chance instanceof Number num) {
                chances.put(slot.getKey(), num.floatValue());
            }
        }
        return new org.bukkit.block.spawner.SpawnerEntry.Equipment(new KeyLootTable(key), chances);
    }
}
