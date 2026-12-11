package dev.magnetite.bridge.generator;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.server.Text;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** An entity a block populator spawned into a limited region, saved data until final. */
@SuppressWarnings({"deprecation", "removal"})
public final class GenEntity implements InvocationHandler {

    private final Home region;
    private final EntityType type;
    private final RegionStore.Saved saved;
    private @Nullable MagnetitePersistentDataContainer pdc;
    // The entity in the world once an unspawned entity was added, every call goes there.
    private volatile @Nullable Entity live;

    /** Where an entity that is not in a world yet belongs. */
    interface Home {
        /** Returns the world the entity belongs to. */
        org.bukkit.World getWorld();

        /** Tells whether the entity may move to a location. */
        boolean isInRegion(Location to);
    }

    private GenEntity(Home region, EntityType type, RegionStore.Saved saved) {
        this.region = region;
        this.type = type;
        this.saved = saved;
    }

    /** Wraps saved data as an entity of its type, null for an unknown type. */
    static @Nullable Entity of(GenLimitedRegion region, RegionStore.Saved saved) {
        return of(new Home() {
            @Override
            public org.bukkit.World getWorld() {
                return region.getWorld();
            }

            @Override
            public boolean isInRegion(Location to) {
                return region.isInRegion(to);
            }
        }, saved);
    }

    private static @Nullable Entity of(Home region, RegionStore.Saved saved) {
        NamespacedKey key = saved.data.get("id") instanceof String s ? NamespacedKey.fromString(s) : null;
        EntityType type = key == null ? null : typeOf(key);
        Class<? extends Entity> shape = type == null ? null : type.getEntityClass();
        if (type == null || shape == null) {
            return null;
        }
        GenEntity handler = new GenEntity(region, type, saved);
        return (Entity) Proxy.newProxyInstance(Entity.class.getClassLoader(), new Class<?>[] {shape}, handler);
    }

    /** Finds an entity type by key, null when unknown. */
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
        Map<String, Object> data = dev.magnetite.bridge.nbt.Nbt.compound();
        data.put("id", type.getKey().toString());
        data.put("Pos", new ArrayList<>(List.of(at.getX(), at.getY(), at.getZ())));
        data.put("Rotation", new ArrayList<>(List.of(at.getYaw(), at.getPitch())));
        data.put("Motion", new ArrayList<>(List.of(0.0, 0.0, 0.0)));
        UUID u = UUID.randomUUID();
        data.put("UUID", new int[] {(int) (u.getMostSignificantBits() >> 32), (int) u.getMostSignificantBits(),
                (int) (u.getLeastSignificantBits() >> 32), (int) u.getLeastSignificantBits()});
        return new RegionStore.Saved(data);
    }

    /** Returns the saved data behind an entity of this kind, null for other entities. */
    static RegionStore.@Nullable Saved savedOf(Object entity) {
        return Proxy.isProxyClass(entity.getClass()) && Proxy.getInvocationHandler(entity) instanceof GenEntity g
                ? g.saved : null;
    }

    private double[] doubles(String key, int n) {
        double[] out = new double[n];
        if (saved.data.get(key) instanceof List<?> l) {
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
        saved.data.put("Pos", new ArrayList<>(List.of(to.getX(), to.getY(), to.getZ())));
        saved.data.put("Rotation", new ArrayList<>(List.of(to.getYaw(), to.getPitch())));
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
            Map<String, Object> out = dev.magnetite.bridge.nbt.Nbt.compound();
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
        return saved.data.containsKey("IsBaby") || org.bukkit.entity.Zombie.class.isAssignableFrom(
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
                            return equipped(slot((EquipmentSlot) a[0]));
                        }
                        case "setItem" -> {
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
                            // Drop chances keep the vanilla values.
                            if (n.endsWith("DropChance") && n.startsWith("set")) {
                                return null;
                            }
                            if (n.endsWith("DropChance")) {
                                return 0.085f;
                            }
                            throw new UnsupportedOperationException("EntityEquipment." + n
                                    + " is not supported for entities in a limited region");
                        }
                    }
                });
    }

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        String n = method.getName();
        Entity now = live;
        if (now != null && !n.equals("hashCode") && !n.equals("equals")) {
            try {
                return method.invoke(now, args);
            } catch (java.lang.reflect.InvocationTargetException e) {
                throw e.getCause();
            }
        }
        if (n.equals("spawnAt") && region instanceof Unspawned) {
            Location at = (Location) a[0];
            if (at.getWorld() == null) {
                throw new IllegalArgumentException("Location has no world");
            }
            moveTo(at);
            return spawnIn(at.getWorld()) != null;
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
                saved.removed = true;
                return null;
            }
            case "teleport", "teleportAsync" -> {
                Location to = a[0] instanceof Location l ? l : ((Entity) a[0]).getLocation();
                moveTo(to);
                return n.equals("teleport") ? true : java.util.concurrent.CompletableFuture.completedFuture(true);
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
                    // Like Paper, the values save as BukkitValues with the entity.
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
                return List.of();
            }
            case "isEmpty" -> {
                return true;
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
                    return InvocationHandler.invokeDefault(self, method, a);
                }
                throw new UnsupportedOperationException(type + "." + n
                        + " is not supported for entities in a limited region");
            }
        }
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> cast(Map<?, ?> m) {
        return (Map<String, Object>) m;
    }

    /** The home of an entity a plugin made without adding it, like an unspawned Paper entity. */
    private static final class Unspawned implements Home {
        private final org.bukkit.World world;

        private Unspawned(org.bukkit.World world) {
            this.world = world;
        }

        @Override
        public org.bukkit.World getWorld() {
            return world;
        }

        // Like an entity outside every level, it may move anywhere before it is added.
        @Override
        public boolean isInRegion(Location to) {
            return true;
        }
    }

    /** Makes an entity in no world yet like Paper createEntity, adding it spawns it there. */
    public static Entity unspawned(org.bukkit.World world, EntityType type, Location at) {
        Entity e = of(new Unspawned(world), fresh(type, at));
        if (e == null) {
            throw new IllegalArgumentException("Cannot create an entity of type " + type);
        }
        return e;
    }

    /** Wraps saved entity data with its id as an entity in no world yet. */
    public static @Nullable Entity unspawned(org.bukkit.World world, Map<String, Object> data) {
        return of(new Unspawned(world), new RegionStore.Saved(data));
    }

    /** Tells whether an object is an entity no world holds yet. */
    public static boolean isUnspawned(Object entity) {
        return Proxy.isProxyClass(entity.getClass()) && Proxy.getInvocationHandler(entity) instanceof GenEntity g
                && g.region instanceof Unspawned && g.live == null;
    }

    /** Copies the saved data of an entity no world holds yet, null for other objects. */
    public static @Nullable Map<String, Object> dataOf(Object entity) {
        if (!isUnspawned(entity)) {
            return null;
        }
        RegionStore.Saved s = savedOf(entity);
        return s == null ? null : dev.magnetite.bridge.nbt.Nbt.decodeCompound(dev.magnetite.bridge.nbt.Nbt.encode(s.data));
    }

    /** Adds an unspawned entity to a world at its own position, like addEntity. */
    public static @Nullable Entity add(Object entity, org.bukkit.World world) {
        if (!(Proxy.isProxyClass(entity.getClass()) && Proxy.getInvocationHandler(entity) instanceof GenEntity g)
                || !(g.region instanceof Unspawned)) {
            return null;
        }
        return g.spawnIn(world);
    }

    // Spawns the saved data in a world, then sets the equipment a plugin gave it meanwhile.
    private synchronized @Nullable Entity spawnIn(org.bukkit.World world) {
        Entity now = live;
        if (now != null) {
            return now;
        }
        if (saved.removed) {
            return null;
        }
        Location at = location();
        at.setWorld(world);
        Map<String, Object> data = new java.util.LinkedHashMap<>(saved.data);
        data.remove("id");
        Entity e = dev.magnetite.bridge.entity.MagnetiteMob.spawn(at, type.getKey().toString(),
                dev.magnetite.bridge.nbt.Nbt.encode(data));
        if (e == null) {
            return null;
        }
        if (e instanceof org.bukkit.entity.LivingEntity le && le.getEquipment() != null) {
            EquipmentSlot[] slots = {EquipmentSlot.HAND, EquipmentSlot.OFF_HAND, EquipmentSlot.FEET,
                EquipmentSlot.LEGS, EquipmentSlot.CHEST, EquipmentSlot.HEAD};
            for (Map.Entry<Integer, ItemStack> slot : saved.equipment.entrySet()) {
                le.getEquipment().setItem(slots[slot.getKey()], slot.getValue());
            }
        }
        live = e;
        return e;
    }
}
