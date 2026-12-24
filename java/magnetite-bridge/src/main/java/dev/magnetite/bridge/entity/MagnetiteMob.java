package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Epoch;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.ShapeClass;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.LiveStack;
import dev.magnetite.bridge.registry.Unimplemented;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.entity.TeleportFlag;
import java.lang.ref.ReferenceQueue;
import java.lang.ref.WeakReference;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Queue;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentLinkedQueue;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Mob;
import org.bukkit.entity.PiglinBrute;
import org.bukkit.entity.Player;
import org.bukkit.entity.Shulker;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** A non player entity backed by the Rust entity table. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteMob implements InvocationHandler {

    private static final int KEPT_TICKS = 600;
    private static final int FLAG_ALIVE = 1;
    private static final int FLAG_NO_AI = 2;
    private static final int FLAG_NAME_VISIBLE = 4;
    private static final int FLAG_BABY = 8;
    private static final int FLAG_GROUND = 16;
    private static final int FLAG_LIVING = 32;
    private static final int FLAG_JOINING = 64;
    private static final int FLAG_GONE = 128;
    private static final int RANDOM = 1;
    private static final int KEPT = 2;
    private static final int SAVED = 4;

    private static final int W_HEALTH = 0;
    private static final int W_TARGET = 1;
    private static final int W_EQUIP = 2;
    // How an item goes in an equipment slot.
    private static final int HEARD = 0;
    private static final int SILENT = 1;
    private static final int EDITED = 2;
    private static final int W_REMOVE = 3;
    private static final int W_TELEPORT = 4;
    private static final int W_NAME = 5;
    private static final int W_AI = 6;
    private static final int W_VELOCITY = 7;
    private static final int W_AGE = 8;

    /** One entity record as Rust sends it. */
    private record Rec(int id, String type, UUID uuid, int dim, double[] pos, double[] vel, float yaw, float pitch,
            double health, double maxHealth, int flags, int target, int age, int fire, String name,
            WornItems worn) {

        static Rec read(Wire.Reader in) {
            int id = in.i32();
            String type = in.text();
            UUID uuid = new UUID(in.i64(), in.i64());
            int dim = in.i32();
            double[] pos = {d(in), d(in), d(in)};
            double[] vel = {d(in), d(in), d(in)};
            float yaw = (float) d(in);
            float pitch = (float) d(in);
            double health = d(in);
            double max = d(in);
            int flags = in.i32();
            int target = in.i32();
            int age = in.i32();
            int fire = in.i32();
            String name = in.text();
            return new Rec(id, type, uuid, dim, pos, vel, yaw, pitch, health, max, flags, target, age, fire, name,
                    WornItems.read(in));
        }

        List<ItemStack> equip() {
            return worn.items();
        }

        private static double d(Wire.Reader in) {
            return Double.longBitsToDouble(in.i64());
        }

        boolean has(int flag) {
            return (flags & flag) != 0;
        }
    }

    private final int id;
    private final EntityType type;
    private @Nullable EntityApi api;
    private Rec rec;
    private long readAt;
    private final boolean snapshot;
    private boolean gone;
    // What the running event says about the entity.
    private @Nullable Rec told;
    private long toldIn;
    // Where the running event says the entity is.
    private double @Nullable [] place;
    private long placeIn;

    // The type of each key Rust sent.
    private static final Map<String, EntityType> TYPES = new ConcurrentHashMap<>();
    // The object of each live entity.
    private static final Map<Integer, Known> LIVE = new ConcurrentHashMap<>();
    private static final ReferenceQueue<Entity> DROPPED = new ReferenceQueue<>();
    // Plugins that hold entities weakly find them again for a while.
    private static final RecentUse<Integer, Entity> RECENT = new RecentUse<>(KEPT_TICKS);
    // Entities no plugin has any more that Rust does not know of yet.
    private static final Queue<Integer> RELEASED = new ConcurrentLinkedQueue<>();

    private static final class Known extends WeakReference<Entity> {

        private final int id;
        private final MagnetiteMob handler;

        Known(Entity entity, MagnetiteMob handler) {
            super(entity, DROPPED);
            this.id = handler.id;
            this.handler = handler;
        }
    }

    private MagnetiteMob(int id, EntityType type, Rec rec, boolean snapshot) {
        this.id = id;
        this.type = type;
        this.rec = rec;
        this.snapshot = snapshot;
        this.readAt = Epoch.now();
    }

    private static @Nullable EntityType typeOf(String typeKey) {
        EntityType known = TYPES.get(typeKey);
        if (known != null) {
            return known;
        }
        EntityType found = findType(typeKey);
        if (found != null) {
            TYPES.put(typeKey, found);
        }
        return found;
    }

    private static @Nullable EntityType findType(String typeKey) {
        NamespacedKey key = NamespacedKey.fromString(typeKey);
        return key == null ? null : Registry.ENTITY_TYPE.get(key);
    }

    private static @Nullable Entity make(Rec rec, boolean snapshot) {
        if (rec.type().equals(DragonPart.TYPE)) {
            return byId(rec.target()) instanceof EnderDragon dragon
                    ? DragonPart.of(dragon, rec.id() - rec.target() - 1) : null;
        }
        EntityType type = typeOf(rec.type());
        Class<? extends Entity> shape = type == null ? null : type.getEntityClass();
        if (type == null || shape == null) {
            return null;
        }
        if (!snapshot) {
            Known known = LIVE.get(rec.id());
            Entity same = known == null ? null : known.get();
            if (same != null && known.handler.type == type && known.handler.rec.uuid().equals(rec.uuid())) {
                known.handler.learn(rec);
                keep(rec, same);
                return same;
            }
        }
        MagnetiteMob handler = new MagnetiteMob(rec.id(), type, rec, snapshot);
        Entity made = EntityClasses.make(shape, handler);
        if (!snapshot) {
            // The new object goes first so that a dropped one of the same entity frees nothing.
            LIVE.put(rec.id(), new Known(made, handler));
            keep(rec, made);
            collect();
        }
        return made;
    }

    private static void keep(Rec rec, Entity entity) {
        if (!rec.has(FLAG_JOINING) && !rec.has(FLAG_GONE)) {
            RECENT.use(rec.id(), entity);
        }
    }

    // Forgets the objects nobody has any more.
    private static void collect() {
        while (DROPPED.poll() instanceof Known old) {
            if (LIVE.remove(old.id, old)) {
                Unspawned.dropped(old.id);
                RELEASED.add(old.id);
            }
        }
    }

    /** Tells Rust which entities no plugin has any more. */
    public static void release() {
        RECENT.tick();
        collect();
        List<Integer> ids = new ArrayList<>();
        for (Integer id = RELEASED.poll(); id != null; id = RELEASED.poll()) {
            if (!LIVE.containsKey(id)) {
                ids.add(id);
            }
        }
        if (!ids.isEmpty()) {
            Unspawned.released(ids);
        }
    }

    private void learn(Rec fresh) {
        rec = fresh;
        gone = false;
        readAt = Epoch.now();
    }

    // The live object of an entity that tells what an event says until the event ends.
    private static @Nullable Entity tell(Rec rec) {
        Entity e = make(rec, false);
        Known known = LIVE.get(rec.id());
        if (known != null && known.get() == e) {
            known.handler.told = rec;
            known.handler.toldIn = Epoch.event();
        }
        return e;
    }

    /** Creates the entity of a record Rust sent with an event. */
    public static @Nullable LivingEntity of(int id, String typeKey, UUID uuid, World world, double[] at,
            double health, boolean dead) {
        int flags = (dead ? 0 : FLAG_ALIVE) | FLAG_LIVING;
        Rec rec = new Rec(id, typeKey, uuid, dimOf(world), at, new double[3], 0, 0, health, health, flags, -1, 0, 0,
                "", WornItems.none());
        HostCall.Result r = HostCall.call(HostCall.MOB_GET, 0, new Wire.Writer().i32(id).toBytes());
        if (r.ok()) {
            Rec live = Rec.read(r.reader());
            rec = new Rec(id, typeKey, uuid, live.dim(), at, live.vel(), live.yaw(), live.pitch(), health,
                    Math.max(health, live.maxHealth()), (live.flags() & ~FLAG_ALIVE) | (flags & FLAG_ALIVE),
                    live.target(), live.age(), live.fire(), live.name(), live.worn());
        }
        return tell(rec) instanceof LivingEntity living ? living : null;
    }

    /** Creates a mob that is about to spawn and has no id yet. */
    public static @Nullable Entity embryo(String typeKey, World world, double[] at) {
        Rec rec = new Rec(-1, typeKey, UUID.randomUUID(), dimOf(world), at, new double[3], 0, 0, 20, 20,
                FLAG_ALIVE | FLAG_LIVING, -1, 0, 0, "", WornItems.none());
        return make(rec, true);
    }

    /** Returns the Rust index of a world. */
    public static int dimOf(World world) {
        return world instanceof MagnetiteWorld known ? known.rustId() : 0;
    }

    /** Wraps an entity from a record Rust wrote. */
    public static @Nullable Entity wrap(Wire.Reader in) {
        return make(Rec.read(in), false);
    }

    /** Wraps an entity by id. */
    public static @Nullable Entity byId(int id) {
        return there(HostCall.call(HostCall.MOB_GET, 0, new Wire.Writer().i32(id).toBytes()));
    }

    // Nobody finds an entity that left its world.
    private static @Nullable Entity there(HostCall.Result r) {
        Rec rec = r.ok() ? Rec.read(r.reader()) : null;
        return rec == null || rec.has(FLAG_GONE) ? null : make(rec, false);
    }

    /** Wraps the entity with a unique id. */
    public static @Nullable Entity byUuid(UUID uuid) {
        HostCall.Result r = HostCall.call(HostCall.MOB_GET, 0, new Wire.Writer().i32(-1)
                .i64(uuid.getMostSignificantBits()).i64(uuid.getLeastSignificantBits()).toBytes());
        return there(r);
    }

    /** Wraps an entity an event names. */
    public static @Nullable Entity ref(int id, String typeKey, World world, double[] at) {
        if (id >= 0) {
            HostCall.Result r = HostCall.call(HostCall.MOB_GET, 0, new Wire.Writer().i32(id).toBytes());
            Entity live = r.ok() ? make(Rec.read(r.reader()), false) : null;
            if (live != null) {
                placed(id, live, at);
                return live;
            }
        }
        EntityType type = typeOf(typeKey);
        int flags = FLAG_ALIVE | (type != null && type.isAlive() ? FLAG_LIVING : 0);
        Rec rec = new Rec(id, typeKey, new UUID(0x4d61676eL, id), dimOf(world), at, new double[3], 0, 0, 20, 20,
                flags, -1, 0, 0, "", WornItems.none());
        return make(rec, true);
    }

    // The entity stands where the event says until the event ends.
    private static void placed(int id, Entity live, double[] at) {
        Known known = LIVE.get(id);
        if (known != null && known.get() == live && Epoch.event() != 0) {
            known.handler.place = at;
            known.handler.placeIn = Epoch.event();
        }
    }

    private double[] pos() {
        double[] event = place;
        return event != null && placeIn == Epoch.event() ? event : rec().pos();
    }

    /** Runs an event about a projectile so that getShooter answers even where Rust may not read the projectile. */
    public static void duringShot(Entity projectile, @Nullable Entity shooter, Runnable event) {
        MobState.duringShot(projectile.getEntityId(), shooter, event);
    }

    /** Wraps the entity record a host call returned. */
    public static @Nullable Entity fromRecord(Wire.Reader in) {
        return make(Rec.read(in), false);
    }

    /** Spawns an entity and returns it at once. */
    public static @Nullable Entity spawn(Location at, EntityType type) {
        return spawn(at, type, CreatureSpawnEvent.SpawnReason.CUSTOM);
    }

    /** Spawns an entity with the reason its spawn event tells. */
    public static @Nullable Entity spawn(Location at, EntityType type, CreatureSpawnEvent.SpawnReason reason) {
        return spawn(at, type, reason, true);
    }

    /** Spawns an entity and rolls its looks and gear when asked to. */
    public static @Nullable Entity spawn(Location at, EntityType type, CreatureSpawnEvent.SpawnReason reason,
            boolean randomize) {
        return spawn(at, type.getKey().toString(), null, reason, randomize);
    }

    /** The spawn reason with this name. */
    public static CreatureSpawnEvent.SpawnReason spawnReason(String name) {
        try {
            return CreatureSpawnEvent.SpawnReason.valueOf(name);
        } catch (IllegalArgumentException e) {
            return CreatureSpawnEvent.SpawnReason.DEFAULT;
        }
    }

    /** Spawns an entity from saved network NBT and returns it at once. */
    public static @Nullable Entity spawn(Location at, String typeKey, byte @Nullable [] data) {
        return spawn(at, typeKey, data, CreatureSpawnEvent.SpawnReason.CUSTOM, false);
    }

    /** Makes an entity that waits until it is added to a world. */
    static @Nullable Entity make(Location at, String typeKey, byte @Nullable [] data) {
        return spawn(at, typeKey, data, CreatureSpawnEvent.SpawnReason.DEFAULT, data == null ? RANDOM | KEPT : KEPT | SAVED);
    }

    private static @Nullable Entity spawn(Location at, String typeKey, byte @Nullable [] data,
            CreatureSpawnEvent.SpawnReason reason, boolean randomize) {
        return spawn(at, typeKey, data, reason, randomize ? RANDOM : 0);
    }

    private static @Nullable Entity spawn(Location at, String typeKey, byte @Nullable [] data,
            CreatureSpawnEvent.SpawnReason reason, int flags) {
        World w = at.getWorld();
        Wire.Writer in = new Wire.Writer().text(typeKey);
        dbl(dbl(dbl(in, at.getX()), at.getY()), at.getZ());
        in.bytes(data == null ? new byte[0] : data).text(reason.name()).i32(flags);
        dbl(dbl(in, at.getYaw()), at.getPitch());
        HostCall.Result r = HostCall.call(HostCall.MOB_SPAWN, w == null ? 0 : dimOf(w), in.toBytes());
        return r.ok() ? make(Rec.read(r.reader()), false) : null;
    }

    /** Lists the non player entities of a world by Rust world index. */
    public static List<Entity> list(int dim) {
        List<Entity> out = new ArrayList<>();
        HostCall.Result r = HostCall.call(HostCall.MOB_LIST, dim, new byte[0]);
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            Entity e = make(Rec.read(in), false);
            if (e != null) {
                out.add(e);
            }
        }
        return out;
    }

    /** The players and other entities close to an area. A player maps to true when it surely touches the area. */
    public record Near(Map<Integer, Boolean> players, List<Entity> inside, List<EnderDragon> dragons) {
    }

    /** Lists the entities that touch an area of a world. None when Rust does not answer. */
    public static @Nullable Near near(int dim, BoundingBox box) {
        Wire.Writer area = new Wire.Writer();
        dbl(dbl(dbl(area, box.getMinX()), box.getMinY()), box.getMinZ());
        dbl(dbl(dbl(area, box.getMaxX()), box.getMaxY()), box.getMaxZ());
        HostCall.Result r = HostCall.call(HostCall.MOB_LIST, dim, area.toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        Map<Integer, Boolean> players = new HashMap<>();
        for (int i = in.i32(); i > 0; i--) {
            players.put(in.i32(), in.i32() != 0);
        }
        List<Entity> inside = new ArrayList<>();
        List<EnderDragon> dragons = new ArrayList<>();
        for (int i = in.i32(); i > 0; i--) {
            Entity e = make(Rec.read(in), false);
            boolean touches = in.i32() != 0;
            if (e != null && touches) {
                inside.add(e);
            }
            if (e instanceof EnderDragon dragon) {
                dragons.add(dragon);
            }
        }
        return new Near(players, inside, dragons);
    }

    /** The entity id. */
    int id() {
        return id;
    }

    EntityType type() {
        return type;
    }

    UUID uuid() {
        return rec.uuid();
    }

    /** Where the entity is now. */
    Location location() {
        Rec r = rec();
        double[] at = pos();
        return new Location(world(), at[0], at[1], at[2], r.yaw(), r.pitch());
    }

    /** Makes the next read ask Rust again. */
    void dirty() {
        readAt = Long.MIN_VALUE;
    }

    private EntityApi api() {
        EntityApi a = api;
        if (a == null) {
            a = new EntityApi(this);
            api = a;
        }
        return a;
    }

    // Rereads the record once something may have changed it.
    private Rec rec() {
        Rec event = told;
        if (event != null && toldIn == Epoch.event()) {
            return event;
        }
        if (snapshot || gone || id < 0) {
            return rec;
        }
        long now = Epoch.now();
        if (now != readAt) {
            HostCall.Result r = HostCall.call(HostCall.MOB_GET, 0, new Wire.Writer().i32(id).toBytes());
            if (r.ok()) {
                rec = Rec.read(r.reader());
            } else if (r.code() == -1) {
                gone = true;
            }
            readAt = now;
        }
        return rec;
    }

    /** Lets the next read ask Rust again. */
    void refresh() {
        readAt = Long.MIN_VALUE;
    }

    /** Tells whether the entity left its world. */
    boolean gone() {
        return rec().has(FLAG_GONE) || gone;
    }

    /** Tells whether a world has the entity. */
    boolean inWorld() {
        return id >= 0 && !gone() && !rec().has(FLAG_JOINING);
    }

    private void write(int kind, int world, Wire.Writer body) {
        if (id < 0) {
            return;
        }
        Wire.Writer w = new Wire.Writer().i32(id).i32(kind).raw(body.toBytes());
        HostCall.call(HostCall.MOB_WRITE, world, w.toBytes());
        readAt = Long.MIN_VALUE;
        told = null;
        if (kind == W_TELEPORT) {
            place = null;
        }
    }

    /** Puts the entity at a place. */
    void move(Location to, int keep) {
        Wire.Writer body = new Wire.Writer();
        dbl(dbl(dbl(dbl(dbl(body, to.getX()), to.getY()), to.getZ()), to.getYaw()), to.getPitch());
        write(W_TELEPORT, dimOf(to.getWorld()), body.i32(keep));
    }

    private World world() {
        World world = MagnetiteWorld.byRustId(rec().dim());
        return world == null ? Bukkit.getWorlds().getFirst() : world;
    }

    private static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    private @Nullable LivingEntity target() {
        int t = rec().target();
        if (t < 0) {
            return null;
        }
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (p.getEntityId() == t) {
                return p;
            }
        }
        Entity e = byId(t);
        return e instanceof LivingEntity l ? l : null;
    }

    // Hands, armor, body and saddle.
    private static final int SLOTS = 8;

    private static int slotIndex(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> 0;
            case OFF_HAND -> 1;
            case FEET -> 2;
            case LEGS -> 3;
            case CHEST -> 4;
            case HEAD -> 5;
            case BODY -> 6;
            case SADDLE -> 7;
        };
    }

    private ItemStack equipment(int slot) {
        List<ItemStack> list = rec().equip();
        ItemStack worn = slot >= 0 && slot < list.size() ? list.get(slot).clone() : ItemStack.empty();
        return LiveStack.tie(worn, () -> rec().equip().get(slot), stack -> setEquipment(slot, stack, EDITED));
    }

    private void setEquipment(int slot, @Nullable ItemStack stack) {
        setEquipment(slot, stack, HEARD);
    }

    private void setEquipment(int slot, @Nullable ItemStack stack, int how) {
        if (slot < 0) {
            return;
        }
        write(W_EQUIP, rec().dim(), new Wire.Writer().i32(slot).bytes(ItemCodec.encode(stack)).i32(how));
        List<ItemStack> list = rec.equip();
        if (slot < list.size()) {
            list.set(slot, stack == null ? ItemStack.empty() : stack.clone());
        }
    }

    // The drop chance of a slot.
    private float dropChance(int slot) {
        if (slot < 0 || id < 0) {
            return 0F;
        }
        HostCall.Result r = EntityHost.ask(EntityHost.query(id, EntityHost.Q_DROP_CHANCES));
        if (!r.ok()) {
            return 0.085F;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        float out = slot < n ? 0F : 0.085F;
        for (int i = 0; i < n; i++) {
            float v = (float) Double.longBitsToDouble(in.i64());
            if (i == slot) {
                out = v;
            }
        }
        return out;
    }

    private void setDropChance(int slot, float chance) {
        if (slot >= 0 && id >= 0) {
            EntityHost.action(id, EntityHost.DROP_CHANCE, new byte[0], slot, Double.doubleToLongBits(chance));
        }
    }

    private static int dropSlot(String method) {
        if (method.contains("MainHand")) {
            return 0;
        }
        if (method.contains("OffHand")) {
            return 1;
        }
        if (method.contains("Boots")) {
            return 2;
        }
        if (method.contains("Leggings")) {
            return 3;
        }
        return method.contains("Chestplate") ? 4 : 5;
    }

    /** Refuses a health outside of what the entity can have. */
    static void checkHealth(LivingEntity entity, double health) {
        double max = entity.getMaxHealth();
        if (health < 0 || health > max) {
            AttributeInstance base = entity.getAttribute(Attribute.MAX_HEALTH);
            throw new IllegalArgumentException(String.format(
                    "Health value (%s) must be between 0 and %s. (attribute base value: %s%s)", health, max,
                    base == null ? max : base.getBaseValue(),
                    entity instanceof Player player ? ", player: " + player.getName() : ""));
        }
    }

    // Whether a setter with an optional silent flag is heard.
    private static int sound(Object[] args) {
        return Boolean.TRUE.equals(args[args.length - 1]) ? SILENT : HEARD;
    }

    private EntityEquipment equipmentView(Entity holder) {
        MagnetiteMob self = this;
        return (EntityEquipment) Proxy.newProxyInstance(EntityEquipment.class.getClassLoader(),
                new Class<?>[] {EntityEquipment.class}, (p, method, args) -> {
                    String n = method.getName();
                    switch (n) {
                        case "getItemInMainHand" -> {
                            return self.equipment(0);
                        }
                        case "getItemInOffHand" -> {
                            return self.equipment(1);
                        }
                        case "getBoots" -> {
                            return self.equipment(2);
                        }
                        case "getLeggings" -> {
                            return self.equipment(3);
                        }
                        case "getChestplate" -> {
                            return self.equipment(4);
                        }
                        case "getHelmet" -> {
                            return self.equipment(5);
                        }
                        case "setItemInMainHand" -> self.setEquipment(0, (ItemStack) args[0], sound(args));
                        case "setItemInOffHand" -> self.setEquipment(1, (ItemStack) args[0], sound(args));
                        case "setBoots" -> self.setEquipment(2, (ItemStack) args[0], sound(args));
                        case "setLeggings" -> self.setEquipment(3, (ItemStack) args[0], sound(args));
                        case "setChestplate" -> self.setEquipment(4, (ItemStack) args[0], sound(args));
                        case "setHelmet" -> self.setEquipment(5, (ItemStack) args[0], sound(args));
                        case "getItem" -> {
                            return self.equipment(slotIndex((EquipmentSlot) args[0]));
                        }
                        case "setItem" -> self.setEquipment(slotIndex((EquipmentSlot) args[0]), (ItemStack) args[1],
                                sound(args));
                        case "getItemInHand" -> {
                            return self.equipment(0);
                        }
                        case "setItemInHand" -> self.setEquipment(0, (ItemStack) args[0]);
                        case "clear" -> {
                            for (int i = 0; i < SLOTS; i++) {
                                self.setEquipment(i, null);
                            }
                        }
                        case "setArmorContents" -> {
                            ItemStack[] items = (ItemStack[]) args[0];
                            for (int i = 0; i < 4; i++) {
                                self.setEquipment(i + 2, items != null && i < items.length ? items[i] : null);
                            }
                        }
                        case "getHolder" -> {
                            return holder;
                        }
                        case "getItemInMainHandDropChance", "getItemInOffHandDropChance", "getBootsDropChance",
                                "getLeggingsDropChance", "getChestplateDropChance", "getHelmetDropChance" -> {
                            return self.dropChance(dropSlot(n));
                        }
                        case "getItemInHandDropChance" -> {
                            return self.dropChance(0);
                        }
                        case "setItemInHandDropChance" -> self.setDropChance(0, (Float) args[0]);
                        case "getDropChance" -> {
                            return self.dropChance(slotIndex((EquipmentSlot) args[0]));
                        }
                        case "setItemInMainHandDropChance", "setItemInOffHandDropChance", "setBootsDropChance",
                                "setLeggingsDropChance", "setChestplateDropChance", "setHelmetDropChance" -> {
                            self.setDropChance(dropSlot(n), (Float) args[0]);
                        }
                        case "setDropChance" -> self.setDropChance(slotIndex((EquipmentSlot) args[0]), (Float) args[1]);
                        case "getArmorContents" -> {
                            return new ItemStack[] {self.equipment(2), self.equipment(3), self.equipment(4),
                                self.equipment(5)};
                        }
                        case "hashCode" -> {
                            return self.id;
                        }
                        case "equals" -> {
                            return p == args[0];
                        }
                        case "toString" -> {
                            return "MagnetiteEquipment{" + self.id + "}";
                        }
                        default -> {
                            if (method.isDefault()) {
                                return InvocationHandler.invokeDefault(p, method, args);
                            }
                            throw Unimplemented.of("EntityEquipment." + n);
                        }
                    }
                    return null;
                });
    }

    // A species method of MobState.
    private @Nullable Object species(Object proxy, Method method, Object[] a) {
        Object state = MobState.invoke(id, proxy, method, a);
        if (state != MobState.SKIP) {
            readAt = Long.MIN_VALUE;
        }
        return state;
    }

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        int count = a.length;
        // Items.
        if (id >= 0 && !rec.has(FLAG_LIVING)) {
            Object thing = ThingState.invoke(id, proxy, method, a);
            if (thing != ThingState.SKIP) {
                readAt = Long.MIN_VALUE;
                return thing;
            }
        }
        switch (method.getName()) {
            case "getType" -> {
                return type;
            }
            case "getEntityId" -> {
                return id;
            }
            case "getUniqueId" -> {
                return rec.uuid();
            }
            case "getWorld" -> {
                return world();
            }
            case "getLocation" -> {
                Location now = location();
                if (count == 1 && a[0] instanceof Location loc) {
                    loc.setWorld(now.getWorld());
                    loc.set(now.getX(), now.getY(), now.getZ());
                    loc.setRotation(now.getYaw(), now.getPitch());
                    return loc;
                }
                return now;
            }
            case "getEyeLocation" -> {
                Location at = location();
                at.setY(at.getY() + api().eyeHeight());
                return at;
            }
            case "getVelocity" -> {
                double[] v = rec().vel();
                return new Vector(v[0], v[1], v[2]);
            }
            case "setVelocity" -> {
                // A shulker never moves by itself.
                if (proxy instanceof Shulker) {
                    return null;
                }
                Vector v = (Vector) a[0];
                write(W_VELOCITY, 0, dbl(dbl(dbl(new Wire.Writer(), v.getX()), v.getY()), v.getZ()));
                return null;
            }
            case "teleport" -> {
                // Enderman teleport takes no target.
                if (count == 0) {
                    return species(proxy, method, a);
                }
                Location target = a[0] instanceof Entity e ? e.getLocation() : (Location) a[0];
                Preconditions.checkArgument(target != null, "location cannot be null");
                Preconditions.checkArgument(target.getWorld() != null, "Target world cannot be null");
                target.checkFinite();
                Entity self = (Entity) proxy;
                // Nothing moves before it joined its world.
                if (!self.isValid()) {
                    return false;
                }
                Location to = Teleports.ask(self, target);
                if (to == null) {
                    return false;
                }
                TeleportFlag[] flags = a[count - 1] instanceof TeleportFlag[] f ? f : null;
                boolean position = target.getWorld() == self.getWorld() && !self.isInsideVehicle();
                // A listener that moved the target leaves nothing relative.
                int keep = to.equals(target) ? Teleports.bits(Teleports.relative(flags, position)) : 0;
                move(to, keep);
                return true;
            }
            case "getHealth" -> {
                return rec().health();
            }
            case "getMaxHealth" -> {
                AttributeInstance max = ((LivingEntity) proxy).getAttribute(Attribute.MAX_HEALTH);
                return max == null ? rec().maxHealth() : max.getValue();
            }
            case "setHealth" -> {
                checkHealth((LivingEntity) proxy, (Double) a[0]);
                write(W_HEALTH, 0, dbl(new Wire.Writer(), (Double) a[0]));
                return null;
            }
            case "damage" -> {
                // Paper damages through the hurt path.
                if (id >= 0) {
                    double amount = (Double) a[0];
                    if (count == 2 && a[1] instanceof DamageSource source) {
                        EntityState.damage(id, amount, source);
                    } else {
                        EntityState.damage(id, amount, count == 2 ? (Entity) a[1] : null);
                    }
                    readAt = Long.MIN_VALUE;
                }
                return null;
            }
            case "addPotionEffect" -> {
                return id >= 0 && EntityState.addEffect(id, (PotionEffect) a[0]);
            }
            case "addPotionEffects" -> {
                @SuppressWarnings("unchecked")
                Collection<PotionEffect> effects =
                        (Collection<PotionEffect>) a[0];
                return id >= 0 && EntityState.addEffects(id, effects);
            }
            case "removePotionEffect" -> {
                if (id >= 0) {
                    EntityState.removeEffect(id, (PotionEffectType) a[0]);
                }
                return null;
            }
            case "clearActivePotionEffects" -> {
                return id >= 0 && EntityState.clearEffects(id);
            }
            case "getActivePotionEffects" -> {
                return id < 0 ? new ArrayList<>() : EntityState.effects(id);
            }
            case "hasPotionEffect" -> {
                return id >= 0 && EntityState.effect(id, (PotionEffectType) a[0]) != null;
            }
            case "getPotionEffect" -> {
                return id < 0 ? null : EntityState.effect(id, (PotionEffectType) a[0]);
            }
            case "getAttribute" -> {
                return id < 0 ? null : EntityState.attribute(id, (Attribute) a[0]);
            }
            case "getScoreboardTags" -> {
                return id < 0 ? new HashSet<String>() : EntityState.tags(id);
            }
            case "addScoreboardTag" -> {
                return id >= 0 && EntityState.addTag(id, (String) a[0]);
            }
            case "removeScoreboardTag" -> {
                return id >= 0 && EntityState.removeTag(id, (String) a[0]);
            }
            case "isDead" -> {
                return !rec().has(FLAG_ALIVE) || gone;
            }
            case "isValid" -> {
                return rec().has(FLAG_ALIVE) && !rec().has(FLAG_JOINING) && !gone;
            }
            case "remove" -> {
                write(W_REMOVE, 0, new Wire.Writer());
                return null;
            }
            case "createSnapshot" -> {
                return MagnetiteEntitySnapshot.of(id, type, false);
            }
            case "copy" -> {
                EntitySnapshot copy = MagnetiteEntitySnapshot.of(id, type, true);
                Preconditions.checkArgument(copy != null, "Error creating new entity.");
                return count == 1 ? copy.createEntity((Location) a[0]) : copy.createEntity(((Entity) proxy).getWorld());
            }
            case "isOnGround" -> {
                return rec().has(FLAG_GROUND);
            }
            case "getFireTicks" -> {
                // The live fire ticks.
                Object live = id >= 0 ? MobState.get(id, "fire_ticks") : null;
                return live instanceof Number n ? n.intValue() : rec().fire();
            }
            case "getName" -> {
                return EntityNames.text((Entity) proxy);
            }
            case "customName" -> {
                if (count == 1) {
                    write(W_NAME, 0, new Wire.Writer().text(a[0] == null ? "" : Text.toJson((Component) a[0]))
                            .i32(rec().has(FLAG_NAME_VISIBLE) ? 1 : 0));
                    return null;
                }
                String json = rec().name();
                return json.isEmpty() ? null : Text.fromJson(json);
            }
            case "getCustomName" -> {
                String json = rec().name();
                return json.isEmpty() ? null : Text.toLegacy(Text.fromJson(json));
            }
            case "setCustomName" -> {
                Component c = a[0] == null ? null : Text.fromLegacy((String) a[0]);
                write(W_NAME, 0, new Wire.Writer().text(c == null ? "" : Text.toJson(c))
                        .i32(rec().has(FLAG_NAME_VISIBLE) ? 1 : 0));
                return null;
            }
            case "isCustomNameVisible" -> {
                return rec().has(FLAG_NAME_VISIBLE);
            }
            case "setCustomNameVisible" -> {
                write(W_NAME, 0, new Wire.Writer().text(rec().name()).i32((Boolean) a[0] ? 1 : 0));
                return null;
            }
            case "hasAI" -> {
                return proxy instanceof Mob && !rec().has(FLAG_NO_AI);
            }
            case "setAI" -> {
                write(W_AI, 0, new Wire.Writer().i32((Boolean) a[0] ? 1 : 0));
                return null;
            }
            case "getTarget" -> {
                // The wither aims each head on its own.
                return count == 1 ? species(proxy, method, a) : target();
            }
            case "setTarget" -> {
                if (count == 2) {
                    return species(proxy, method, a);
                }
                int t = a[0] == null ? -1 : ((Entity) a[0]).getEntityId();
                write(W_TARGET, 0, new Wire.Writer().i32(t));
                return null;
            }
            case "getEquipment" -> {
                return equipmentView((Entity) proxy);
            }
            case "isAdult" -> {
                return !rec().has(FLAG_BABY);
            }
            case "setBaby" -> {
                // A piglin brute is always grown.
                if (proxy instanceof PiglinBrute) {
                    return null;
                }
                // Zombie setBaby takes the wanted state.
                boolean baby = count == 0 || (Boolean) a[0];
                write(W_AGE, 0, new Wire.Writer().i32(baby ? -24000 : 0));
                return null;
            }
            case "isBaby" -> {
                return rec().has(FLAG_BABY);
            }
            case "setAdult" -> {
                write(W_AGE, 0, new Wire.Writer().i32(0));
                return null;
            }
            case "getAge" -> {
                Object age = id < 0 ? MobState.SKIP : species(proxy, method, a);
                return age != MobState.SKIP ? age : rec().has(FLAG_BABY) ? -24000 : 0;
            }
            case "setAge" -> {
                if (id >= 0 && species(proxy, method, a) != MobState.SKIP) {
                    return null;
                }
                write(W_AGE, 0, new Wire.Writer().i32((Integer) a[0]));
                return null;
            }
            case "hashCode" -> {
                return id;
            }
            case "equals" -> {
                return proxy == a[0] || id >= 0 && a[0] instanceof Entity other && other.getEntityId() == id;
            }
            case "toString" -> {
                Class<?> kind = type.getEntityClass();
                return "Craft" + (kind == null ? "Entity" : kind.getSimpleName()) + "{uuid=" + rec().uuid() + "}";
            }
            default -> {
                Object state = MobState.invoke(id, proxy, method, a);
                if (state != MobState.SKIP) {
                    readAt = Long.MIN_VALUE;
                    return state;
                }
                Object common = api().invoke(proxy, method, a);
                if (common != EntityApi.SKIP) {
                    return common;
                }
                if (method.isDefault()) {
                    return ShapeClass.invokeDefault(proxy, method, a);
                }
                throw Unimplemented.of("Entity." + method.getName() + " on mobs");
            }
        }
    }
}
