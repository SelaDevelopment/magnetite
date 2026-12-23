package dev.magnetite.bridge.generator;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.ShapeClass;
import dev.magnetite.bridge.entity.EntityClasses;
import dev.magnetite.bridge.entity.EntityTypeFacts;
import dev.magnetite.bridge.entity.HandledEntity;
import dev.magnetite.bridge.generator.HiddenCall.Step;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.server.Text;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.EnumMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import net.kyori.adventure.text.Component;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Zombie;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** An entity a block populator spawned into a limited region. */
@SuppressWarnings({"deprecation", "removal"})
public final class GenEntity implements InvocationHandler {

    // Methods that act on a world or its players.
    private static final Set<String> IN_WORLD = Set.of("addAttachment", "attack", "collidesAt",
            "damage", "detonate", "dropItem", "duplicateAllay", "explode", "getBossBar", "getChunk",
            "getCombatTracker", "getDragonBattle", "getLastTwoTargetBlocks", "getLineOfSight", "getNearbyEntities",
            "getParts", "getPathfinder", "getScheduler", "getTargetBlock", "getTargetBlockExact", "getTargetBlockFace",
            "getTargetBlockInfo", "getTargetEntity", "getTargetEntityInfo", "hasLineOfSight", "hitEntity",
            "launchProjectile", "pullHookedEntity", "rangedAttack", "rayTraceBlocks", "rayTraceEntities",
            "removeAttachment", "shear", "spawnAt", "spigot", "splash",
            "teleportRandomly", "teleportTowards", "wouldCollideUsing", "zombify");
    private static final Method EQUIPMENT = method(LivingEntity.class, "getEquipment");

    private final GenLimitedRegion region;
    private final EntityType type;
    private final RegionStore.Saved saved;
    private @Nullable Entity self;
    private @Nullable MagnetitePersistentDataContainer pdc;

    private GenEntity(GenLimitedRegion region, EntityType type, RegionStore.Saved saved) {
        this.region = region;
        this.type = type;
        this.saved = saved;
    }

    /** Wraps saved data as an entity of its type. */
    static @Nullable Entity of(GenLimitedRegion region, RegionStore.Saved saved) {
        GenEntity shown = saved.shown;
        if (shown != null && shown.region == region) {
            return shown.self;
        }
        NamespacedKey key = saved.data.get("id") instanceof String s ? NamespacedKey.fromString(s) : null;
        EntityType type = key == null ? null : typeOf(key);
        Class<? extends Entity> shape = type == null ? null : type.getEntityClass();
        if (type == null || shape == null) {
            return null;
        }
        GenEntity handler = new GenEntity(region, type, saved);
        Entity entity = EntityClasses.make(shape, handler);
        handler.self = entity;
        saved.shown = handler;
        return entity;
    }

    /** Finds an entity type by key. */
    static @Nullable EntityType typeOf(NamespacedKey key) {
        for (EntityType t : EntityType.values()) {
            if (t != EntityType.UNKNOWN && t.getKey().equals(key)) {
                return t;
            }
        }
        return null;
    }

    /** Makes the saved data of a fresh entity. */
    static RegionStore.Saved fresh(EntityType type, Location at) {
        Map<String, Object> data = EntityTypeFacts.saved(type);
        data.put("id", type.getKey().toString());
        data.put("Pos", new ArrayList<>(List.of(at.getX(), at.getY(), at.getZ())));
        data.put("Rotation", new ArrayList<>(List.of(at.getYaw(), at.getPitch())));
        data.put("Motion", new ArrayList<>(List.of(0.0, 0.0, 0.0)));
        data.put("UUID", Nbt.uuid(UUID.randomUUID()));
        return new RegionStore.Saved(data);
    }

    /** Returns the saved data behind an entity of this kind. */
    static RegionStore.@Nullable Saved savedOf(Object entity) {
        return HandledEntity.handlerOf(entity) instanceof GenEntity g ? g.saved : null;
    }

    private double[] doubles(String key, int n) {
        return numbers(saved.data.get(key), n);
    }

    private static double[] numbers(@Nullable Object list, int n) {
        double[] out = new double[n];
        if (list instanceof List<?> l) {
            for (int i = 0; i < n && i < l.size(); i++) {
                out[i] = l.get(i) instanceof Number num ? num.doubleValue() : 0;
            }
        }
        return out;
    }

    private Location location() {
        double[] p = doubles("Pos", 3);
        double[] r = doubles("Rotation", 2);
        return new Location(region.getWorld(), p[0], p[1], p[2], (float) r[0], (float) r[1]);
    }

    private void moveTo(Location to) {
        if (!region.isInRegion(to)) {
            throw new IllegalArgumentException("Location " + to + " is not in the region");
        }
        region.dismount(saved);
        saved.data.put("Pos", new ArrayList<>(List.of(to.getX(), to.getY(), to.getZ())));
        saved.data.put("Rotation", new ArrayList<>(List.of(to.getYaw(), to.getPitch())));
    }

    // Riders

    private RegionStore.Saved rider(Object entity) {
        if (entity == self) {
            throw new IllegalArgumentException("Entity cannot ride itself.");
        }
        if (HandledEntity.handlerOf(entity) instanceof GenEntity g && g.region == region) {
            return g.saved;
        }
        throw new IllegalArgumentException("Only an entity of the same region can ride one that waits for its chunk");
    }

    private boolean carry(RegionStore.Saved rider) {
        if (saved.removed || rider.removed || rider.vehicle == saved || saved.rides(rider)) {
            return false;
        }
        region.dismount(rider);
        rider.ride(saved);
        return true;
    }

    private boolean eject() {
        List<RegionStore.Saved> riders = List.copyOf(saved.riders);
        riders.forEach(region::dismount);
        return !riders.isEmpty();
    }

    private boolean leaveVehicle() {
        if (saved.vehicle == null) {
            return false;
        }
        region.dismount(saved);
        return true;
    }

    private List<Entity> riders() {
        List<Entity> out = new ArrayList<>();
        for (RegionStore.Saved rider : saved.riders) {
            Entity entity = of(region, rider);
            if (entity != null) {
                out.add(entity);
            }
        }
        return out;
    }

    private void remove() {
        eject();
        saved.leave();
        saved.removed = true;
    }

    private boolean flag(String key) {
        return saved.data.get(key) instanceof Number n && n.intValue() != 0;
    }

    private void flag(String key, boolean on) {
        if (on) {
            saved.data.put(key, (byte) 1);
        } else {
            saved.data.remove(key);
        }
    }

    private UUID uuid() {
        if (saved.data.get("UUID") instanceof int[] a && a.length == 4) {
            return new UUID(((long) a[0] << 32) | (a[1] & 0xFFFFFFFFL), ((long) a[2] << 32) | (a[3] & 0xFFFFFFFFL));
        }
        return new UUID(0, 0);
    }

    private @Nullable Component name() {
        Object tag = saved.data.get("CustomName");
        if (tag == null) {
            return null;
        }
        return tag instanceof String s ? Component.text(s) : Text.fromJson(toJson(tag).toString());
    }

    private void name(@Nullable Component c) {
        if (c == null) {
            saved.data.remove("CustomName");
            return;
        }
        JsonElement json = JsonParser.parseString(Text.toJson(c));
        if (json instanceof JsonObject o && o.size() == 1 && o.has("text")) {
            saved.data.put("CustomName", o.get("text").getAsString());
        } else {
            saved.data.put("CustomName", fromJson(json));
        }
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

    private Set<String> tags() {
        Set<String> out = new LinkedHashSet<>();
        if (saved.data.get("Tags") instanceof List<?> l) {
            l.forEach(t -> out.add(String.valueOf(t)));
        }
        return out;
    }

    private void tags(Set<String> tags) {
        if (tags.isEmpty()) {
            saved.data.remove("Tags");
        } else {
            saved.data.put("Tags", new ArrayList<Object>(tags));
        }
    }

    private int age() {
        return saved.data.get("Age") instanceof Number n ? n.intValue() : 0;
    }

    private boolean zombieLike() {
        return saved.data.containsKey("IsBaby") || Zombie.class.isAssignableFrom(
                type.getEntityClass() == null ? Entity.class : type.getEntityClass());
    }

    private boolean baby() {
        return zombieLike() ? flag("IsBaby") : age() < 0;
    }

    private void baby(boolean on) {
        if (zombieLike()) {
            flag("IsBaby", on);
        } else {
            saved.data.put("Age", on ? -24000 : 0);
        }
    }

    private static int slot(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> 0;
            case OFF_HAND -> 1;
            case FEET -> 2;
            case LEGS -> 3;
            case CHEST -> 4;
            case HEAD -> 5;
            default -> -1;
        };
    }

    private ItemStack equipped(int slot) {
        ItemStack s = saved.equipment.get(slot);
        return s == null ? ItemStack.empty() : s.clone();
    }

    private void equip(int slot, @Nullable ItemStack stack) {
        if (slot >= 0) {
            saved.equipment.put(slot, stack == null ? ItemStack.empty() : stack.clone());
        }
    }

    private EntityEquipment equipment(Object owner) {
        return (EntityEquipment) Proxy.newProxyInstance(EntityEquipment.class.getClassLoader(),
                new Class<?>[] {EntityEquipment.class}, (p, m, args) -> {
                    Object[] a = args == null ? new Object[0] : args;
                    String n = m.getName();
                    int fixed = switch (n) {
                        case "getItemInMainHand", "setItemInMainHand", "getItemInHand", "setItemInHand" -> 0;
                        case "getItemInOffHand", "setItemInOffHand" -> 1;
                        case "getBoots", "setBoots" -> 2;
                        case "getLeggings", "setLeggings" -> 3;
                        case "getChestplate", "setChestplate" -> 4;
                        case "getHelmet", "setHelmet" -> 5;
                        default -> -1;
                    };
                    if (fixed >= 0) {
                        if (n.startsWith("get")) {
                            return equipped(fixed);
                        }
                        equip(fixed, (ItemStack) a[0]);
                        return null;
                    }
                    switch (n) {
                        case "getItem" -> {
                            if (slot((EquipmentSlot) a[0]) < 0) {
                                return remote(List.of(new Step(EQUIPMENT, new Object[0])), m, a);
                            }
                            return equipped(slot((EquipmentSlot) a[0]));
                        }
                        case "setItem" -> {
                            if (slot((EquipmentSlot) a[0]) < 0) {
                                return remote(List.of(new Step(EQUIPMENT, new Object[0])), m, a);
                            }
                            equip(slot((EquipmentSlot) a[0]), (ItemStack) a[1]);
                            return null;
                        }
                        case "getArmorContents" -> {
                            return new ItemStack[] {equipped(2), equipped(3), equipped(4), equipped(5)};
                        }
                        case "setArmorContents" -> {
                            ItemStack[] items = (ItemStack[]) a[0];
                            for (int i = 0; i < 4; i++) {
                                equip(2 + i, i < items.length ? items[i] : null);
                            }
                            return null;
                        }
                        case "clear" -> {
                            for (int i = 0; i < 6; i++) {
                                equip(i, null);
                            }
                            return null;
                        }
                        case "getHolder" -> {
                            return owner;
                        }
                        case "hashCode" -> {
                            return System.identityHashCode(p);
                        }
                        case "equals" -> {
                            return p == a[0];
                        }
                        case "toString" -> {
                            return "GenEquipment";
                        }
                        default -> {
                            return remote(List.of(new Step(EQUIPMENT, new Object[0])), m, a);
                        }
                    }
                });
    }

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        String n = method.getName();
        if (IN_WORLD.contains(n) || n.equals("teleport") && a.length == 0 || n.equals("copy") && a.length > 0) {
            throw new UnsupportedOperationException(type + "." + n
                    + " needs an entity in a world and this one still waits for its chunk");
        }
        switch (n) {
            case "getType" -> {
                return type;
            }
            case "getLocation" -> {
                Location l = location();
                if (a.length == 1 && a[0] instanceof Location into) {
                    into.setWorld(l.getWorld());
                    into.set(l.getX(), l.getY(), l.getZ());
                    into.setYaw(l.getYaw());
                    into.setPitch(l.getPitch());
                    return into;
                }
                return l;
            }
            case "getX" -> {
                return doubles("Pos", 3)[0];
            }
            case "getY" -> {
                return doubles("Pos", 3)[1];
            }
            case "getZ" -> {
                return doubles("Pos", 3)[2];
            }
            case "getYaw" -> {
                return (float) doubles("Rotation", 2)[0];
            }
            case "getPitch" -> {
                return (float) doubles("Rotation", 2)[1];
            }
            case "getWorld" -> {
                return region.getWorld();
            }
            case "getUniqueId" -> {
                return uuid();
            }
            case "getEntityId" -> {
                return -1;
            }
            case "isValid" -> {
                return !saved.removed;
            }
            case "isDead" -> {
                return saved.removed;
            }
            case "isInWorld" -> {
                return false;
            }
            case "remove" -> {
                remove();
                return null;
            }
            case "teleport", "teleportAsync" -> {
                Location to = a[0] instanceof Location l ? l : ((Entity) a[0]).getLocation();
                moveTo(to);
                return n.equals("teleport") ? true : CompletableFuture.completedFuture(true);
            }
            case "setRotation" -> {
                saved.data.put("Rotation", new ArrayList<>(List.of((Float) a[0], (Float) a[1])));
                return null;
            }
            case "getVelocity" -> {
                double[] v = doubles("Motion", 3);
                return new Vector(v[0], v[1], v[2]);
            }
            case "setVelocity" -> {
                Vector v = (Vector) a[0];
                saved.data.put("Motion", new ArrayList<>(List.of(v.getX(), v.getY(), v.getZ())));
                return null;
            }
            case "customName" -> {
                if (a.length == 0) {
                    return name();
                }
                name((Component) a[0]);
                return null;
            }
            case "getCustomName" -> {
                Component c = name();
                return c == null ? null : Text.toLegacy(c);
            }
            case "setCustomName" -> {
                name(a[0] == null ? null : Text.fromLegacy((String) a[0]));
                return null;
            }
            case "isCustomNameVisible" -> {
                return flag("CustomNameVisible");
            }
            case "setCustomNameVisible" -> {
                flag("CustomNameVisible", (Boolean) a[0]);
                return null;
            }
            case "isSilent" -> {
                return flag("Silent");
            }
            case "setSilent" -> {
                flag("Silent", (Boolean) a[0]);
                return null;
            }
            case "isGlowing" -> {
                return flag("Glowing");
            }
            case "setGlowing" -> {
                flag("Glowing", (Boolean) a[0]);
                return null;
            }
            case "isInvulnerable" -> {
                return flag("Invulnerable");
            }
            case "setInvulnerable" -> {
                flag("Invulnerable", (Boolean) a[0]);
                return null;
            }
            case "hasGravity" -> {
                return !flag("NoGravity");
            }
            case "setGravity" -> {
                flag("NoGravity", !(Boolean) a[0]);
                return null;
            }
            case "hasAI" -> {
                return !flag("NoAI");
            }
            case "setAI" -> {
                flag("NoAI", !(Boolean) a[0]);
                return null;
            }
            case "getRemoveWhenFarAway" -> {
                return !flag("PersistenceRequired");
            }
            case "setRemoveWhenFarAway" -> {
                flag("PersistenceRequired", !(Boolean) a[0]);
                return null;
            }
            case "isPersistent" -> {
                return true;
            }
            case "setPersistent" -> {
                return null;
            }
            case "getFireTicks" -> {
                return saved.data.get("Fire") instanceof Number f ? f.intValue() : 0;
            }
            case "setFireTicks" -> {
                saved.data.put("Fire", (short) (int) (Integer) a[0]);
                return null;
            }
            case "getHealth" -> {
                return saved.data.get("Health") instanceof Number h ? h.doubleValue() : 20.0;
            }
            case "setHealth" -> {
                saved.data.put("Health", (float) (double) (Double) a[0]);
                return null;
            }
            case "getScoreboardTags" -> {
                return tags();
            }
            case "addScoreboardTag" -> {
                Set<String> t = tags();
                boolean added = t.size() < 1024 && t.add((String) a[0]);
                tags(t);
                return added;
            }
            case "removeScoreboardTag" -> {
                Set<String> t = tags();
                boolean removed = t.remove((String) a[0]);
                tags(t);
                return removed;
            }
            case "getPersistentDataContainer" -> {
                MagnetitePersistentDataContainer c = pdc;
                if (c == null) {
                    c = saved.data.get("BukkitValues") instanceof Map<?, ?> m
                            ? MagnetitePersistentDataContainer.fromNbt(cast(m))
                            : new MagnetitePersistentDataContainer();
                    // The values save as BukkitValues with the entity.
                    MagnetitePersistentDataContainer values = c;
                    c.onChange(() -> {
                        if (values.isEmpty()) {
                            saved.data.remove("BukkitValues");
                        } else {
                            saved.data.put("BukkitValues", values.toNbt());
                        }
                    });
                    pdc = c;
                }
                return c;
            }
            case "isAdult" -> {
                return !baby();
            }
            case "isBaby" -> {
                return baby();
            }
            case "setBaby" -> {
                baby(a.length == 0 || (Boolean) a[0]);
                return null;
            }
            case "setAdult" -> {
                baby(false);
                return null;
            }
            case "getAge" -> {
                return age();
            }
            case "setAge" -> {
                saved.data.put("Age", (Integer) a[0]);
                return null;
            }
            case "getEquipment" -> {
                return equipment(self);
            }
            case "getPassengers" -> {
                return riders();
            }
            case "getPassenger" -> {
                List<Entity> riders = riders();
                return riders.isEmpty() ? null : riders.getFirst();
            }
            case "addPassenger" -> {
                return carry(rider(a[0]));
            }
            case "setPassenger" -> {
                RegionStore.Saved rider = rider(a[0]);
                eject();
                return carry(rider);
            }
            case "removePassenger" -> {
                RegionStore.Saved rider = rider(a[0]);
                if (rider.vehicle == saved) {
                    region.dismount(rider);
                }
                return true;
            }
            case "eject" -> {
                return eject();
            }
            case "isEmpty" -> {
                return saved.riders.isEmpty();
            }
            case "getVehicle" -> {
                return saved.vehicle == null ? null : of(region, saved.vehicle);
            }
            case "isInsideVehicle" -> {
                return saved.vehicle != null;
            }
            case "leaveVehicle" -> {
                return leaveVehicle();
            }
            case "hashCode" -> {
                return System.identityHashCode(self);
            }
            case "equals" -> {
                return self == a[0];
            }
            case "toString" -> {
                return "GenEntity{" + type + " at " + location() + "}";
            }
            default -> {
                if (method.isDefault()) {
                    return ShapeClass.invokeDefault(self, method, a);
                }
                return remote(List.of(), method, a);
            }
        }
    }

    private static Method method(Class<?> shape, String name) {
        try {
            return shape.getMethod(name);
        } catch (NoSuchMethodException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Runs a method on the server thread and keeps what it changed. The path leads from the entity to its target. */
    @Nullable Object remote(List<Step> path, Method method, Object[] args) throws Throwable {
        for (Object arg : args) {
            if (HandledEntity.handlerOf(arg) instanceof GenEntity) {
                throw new UnsupportedOperationException(type + "." + method.getName()
                        + " cannot take an entity that still waits for its chunk");
            }
        }
        List<Step> steps = new ArrayList<>(path);
        steps.add(new Step(method, args.clone()));
        Map<String, Object> data = new LinkedHashMap<>(saved.data);
        Map<EquipmentSlot, ItemStack> worn = new EnumMap<>(EquipmentSlot.class);
        saved.equipment.forEach((slot, item) -> worn.put(HiddenCall.SLOTS.get(slot), item));
        HiddenCall.Answer answer = RegionCalls.run(new HiddenCall(region.hidden(), region.getWorld(), data, worn, steps,
                (hidden, value) -> keep(hidden, value, steps)), RegionCalls.LONGEST);
        take(answer);
        return answer.value();
    }

    // Turns what a method returned into something that outlives the hidden entity.
    private @Nullable Object keep(Entity hidden, @Nullable Object value, List<Step> steps) {
        if (value == hidden) {
            return self;
        }
        if (value != null && RegionView.live(value)) {
            return RegionView.of(this, steps, value);
        }
        return switch (value) {
            case ItemStack item -> item.clone();
            case ItemStack[] items -> Arrays.stream(items).map(i -> i == null ? null : i.clone())
                    .toArray(ItemStack[]::new);
            case Entity other when region.hidden().waits(other) -> adopt(other);
            case Map<?, ?> map -> new LinkedHashMap<>(map);
            case Set<?> set -> new LinkedHashSet<>(set);
            case Collection<?> list -> {
                List<@Nullable Object> out = new ArrayList<>(list.size());
                list.forEach(v -> out.add(keep(hidden, v, steps)));
                yield out;
            }
            case null, default -> value;
        };
    }

    // Takes a new entity a method made into the region.
    private @Nullable Entity adopt(Entity made) {
        Map<String, Object> data = region.hidden().save(made);
        region.hidden().drop(made);
        return data == null ? null : of(region, new RegionStore.Saved(data));
    }

    private void take(HiddenCall.Answer answer) {
        Map<String, Object> fresh = answer.data();
        if (fresh == null) {
            remove();
            return;
        }
        double[] at = numbers(fresh.get("Pos"), 3);
        if (!Arrays.equals(at, doubles("Pos", 3))
                && !region.isInRegion(new Location(region.getWorld(), at[0], at[1], at[2]))) {
            throw new IllegalArgumentException("The entity cannot leave the region");
        }
        Map<String, Object> next = new LinkedHashMap<>(fresh);
        // These belong to the region and no hidden entity may change them.
        for (String key : List.of("id", "UUID", "BukkitValues", "Passengers")) {
            Object own = saved.data.get(key);
            if (own == null) {
                next.remove(key);
            } else {
                next.put(key, own);
            }
        }
        saved.data.clear();
        saved.data.putAll(next);
        saved.equipment.clear();
        answer.equipment().forEach((slot, item) -> saved.equipment.put(HiddenCall.SLOTS.indexOf(slot), item));
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> cast(Map<?, ?> m) {
        return (Map<String, Object>) m;
    }
}
