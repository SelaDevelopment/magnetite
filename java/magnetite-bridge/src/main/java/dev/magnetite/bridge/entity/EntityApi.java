package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.scheduler.MagnetiteEntityScheduler;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Predicate;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.key.Namespaced;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.util.TriState;
import org.bukkit.Bukkit;
import org.bukkit.EntityEffect;
import org.bukkit.FluidCollisionMode;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.SoundCategory;
import org.bukkit.Tag;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.block.BlockFace;
import org.bukkit.block.PistonMoveReaction;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.ArmorStand;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityCategory;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Mob;
import org.bukkit.entity.Monster;
import org.bukkit.entity.Player;
import org.bukkit.entity.Pose;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityRegainHealthEvent;
import org.bukkit.event.entity.EntityRemoveEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.metadata.MetadataStoreBase;
import org.bukkit.metadata.MetadataValue;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.ServerOperator;
import org.bukkit.plugin.Plugin;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Common entity methods of non player entities, with state in Rust and Paper only state here. */
final class EntityApi {

    /** Returned when a method is not one of these. */
    static final Object SKIP = MobState.SKIP;

    // What an entity that cannot be read now shows, the vanilla defaults.
    private static final long[] DEFAULTS = defaults();

    // Paper side state of entities by id or uuid, bounded so dead entities do not pile up.
    private static final Map<Integer, EntityDamageEvent> LAST_CAUSE = bounded();
    private static final Map<Integer, Float> HURT_DIRECTION = bounded();
    private static final Map<Integer, MobCombat> COMBAT = bounded();
    private static final Map<UUID, Map<Key, Predicate<Entity>>> ALLIED = new ConcurrentHashMap<>();
    private static final Map<UUID, Set<UUID>> EXEMPTIONS = new ConcurrentHashMap<>();
    private static final Map<UUID, TriState> FRICTION = new ConcurrentHashMap<>();
    private static final Set<UUID> HIDDEN_BY_DEFAULT = ConcurrentHashMap.newKeySet();
    private static final Map<Integer, MagnetiteEntityScheduler> SCHEDULERS = new ConcurrentHashMap<>();
    // The tick the entity schedulers last ran, so a new one counts its delays from there.
    private static volatile long ranTick = Long.MIN_VALUE;
    @SuppressWarnings("deprecation")
    private static final MetadataStoreBase<Entity> METADATA = new MetadataStoreBase<>() {
        @Override
        protected String disambiguate(Entity entity, String key) {
            return entity.getUniqueId() + ":" + key;
        }
    };
    // Like CraftEntity, every entity shares one never operator permissible, made on first use.
    private static final class Perms {
        static final PermissibleBase BASE = new PermissibleBase(new ServerOperator() {
            @Override
            public boolean isOp() {
                return false;
            }

            @Override
            public void setOp(boolean value) {
                // Entities are never operators.
            }
        });

        private Perms() {
        }
    }

    private final MagnetiteMob owner;
    private long[] rec = DEFAULTS;
    private long readTick = Long.MIN_VALUE;
    private @Nullable MagnetitePersistentDataContainer pdc;
    private @Nullable MobPathfinder pathfinder;

    EntityApi(MagnetiteMob owner) {
        this.owner = owner;
    }

    private static <K, V> Map<K, V> bounded() {
        return Collections.synchronizedMap(new LinkedHashMap<>(64, 0.75F, true) {
            @Override
            protected boolean removeEldestEntry(Map.Entry<K, V> eldest) {
                return size() > 4096;
            }
        });
    }

    private static long[] defaults() {
        long[] d = new long[EntityHost.LEN];
        d[PlayerHost.AIR] = 300;
        d[PlayerHost.MAX_AIR] = 300;
        d[PlayerHost.MAX_NO_DAMAGE] = 20;
        d[PlayerHost.FLAGS] = PlayerHost.COLLIDABLE;
        d[PlayerHost.VISUAL_FIRE] = -1;
        d[PlayerHost.KILLER] = -1;
        d[PlayerHost.USE_HAND] = -1;
        d[PlayerHost.VEHICLE] = -1;
        d[EntityHost.PEACEFUL] = -1;
        d[EntityHost.MOB_FLAGS] = EntityHost.AWARE | EntityHost.PERSIST;
        return d;
    }

    /** Runs the entity scheduler tasks of non player entities on the server thread. */
    static void tickSchedulers(long tick) {
        ranTick = tick;
        if (SCHEDULERS.isEmpty()) {
            return;
        }
        for (Map.Entry<Integer, MagnetiteEntityScheduler> e : SCHEDULERS.entrySet()) {
            Entity live = MagnetiteMob.byId(e.getKey());
            if (live == null || !live.isValid()) {
                SCHEDULERS.remove(e.getKey());
                e.getValue().retire();
            } else {
                e.getValue().tick(tick);
            }
        }
    }

    /** Cancels every entity task of a plugin on non player entities. */
    static void cancelSchedulers(Plugin plugin) {
        for (MagnetiteEntityScheduler s : SCHEDULERS.values()) {
            s.cancel(plugin);
        }
    }

    // Record

    private int id() {
        return owner.id();
    }

    private long[] record() {
        int id = id();
        if (id < 0) {
            return rec;
        }
        long tick = Native.currentTick();
        if (tick != readTick) {
            long[] r = EntityHost.read(id);
            if (r != null) {
                rec = r;
            }
            readTick = tick;
        }
        return rec;
    }

    private void dirty() {
        readTick = Long.MIN_VALUE;
        owner.dirty();
    }

    private long field(int f) {
        return record()[f];
    }

    private int intField(int f) {
        return (int) field(f);
    }

    private double dblField(int f) {
        return EntityHost.dbl(field(f));
    }

    private boolean has(long bit) {
        return (field(PlayerHost.FLAGS) & bit) != 0;
    }

    private boolean mob(long bit) {
        return (field(EntityHost.MOB_FLAGS) & bit) != 0;
    }

    private void write(int f, long v) {
        if (id() >= 0) {
            EntityHost.write(id(), f, v);
            dirty();
        }
    }

    private void flag(long bit, boolean on) {
        if (id() >= 0) {
            EntityHost.flag(id(), PlayerHost.FLAGS, bit, on);
            dirty();
        }
    }

    private void mobFlag(long bit, boolean on) {
        if (id() >= 0) {
            EntityHost.flag(id(), EntityHost.MOB_FLAGS, bit, on);
            dirty();
        }
    }

    private void act(int kind, long... args) {
        act(kind, new byte[0], args);
    }

    private void act(int kind, byte[] item, long... args) {
        if (id() >= 0) {
            EntityHost.action(id(), kind, item, args);
            dirty();
        }
    }

    private static @Nullable Entity entity(long id) {
        return PlayerBase.entity(id);
    }

    // Facts of the type that the host knows, the category, the sounds and the loot table.
    private record Facts(String category, String ambient, String hurt, String death, String lootTable,
            float volume, int xp) {
    }

    private Facts facts() {
        HostCall.Result r = id() < 0 ? null : EntityHost.ask(EntityHost.query(id(), EntityHost.Q_FACTS));
        if (r == null || !r.ok()) {
            return new Facts("misc", "", "", "", "", 1.0F, 0);
        }
        Wire.Reader in = r.reader();
        return new Facts(in.text(), in.text(), in.text(), in.text(), in.text(),
                (float) EntityHost.dbl(in.i64()), in.i32());
    }

    private static @Nullable Sound sound(String key) {
        NamespacedKey k = key.isEmpty() ? null : NamespacedKey.fromString(key);
        return k == null ? null : Registry.SOUNDS.get(k);
    }

    private static Sound sound(String key, Sound fallback) {
        Sound s = sound(key);
        return s == null ? fallback : s;
    }

    private static boolean tagged(String tag, EntityType type) {
        Tag<EntityType> t = Bukkit.getTag(Tag.REGISTRY_ENTITY_TYPES, NamespacedKey.minecraft(tag), EntityType.class);
        return t != null && t.isTagged(type);
    }

    private static Object fit(@Nullable Object v, Class<?> type) {
        if (v instanceof Number n) {
            if (type == int.class || type == Integer.class) {
                return n.intValue();
            }
            if (type == float.class || type == Float.class) {
                return n.floatValue();
            }
            if (type == double.class || type == Double.class) {
                return n.doubleValue();
            }
            if (type == long.class || type == Long.class) {
                return n.longValue();
            }
        }
        return v;
    }

    private Location location() {
        return owner.location();
    }

    private Entity self(Object proxy) {
        return (Entity) proxy;
    }

    // Persistent data, backed by the BukkitValues of the entity save.

    private MagnetitePersistentDataContainer pdc() {
        MagnetitePersistentDataContainer c = pdc;
        if (c != null) {
            return c;
        }
        c = new MagnetitePersistentDataContainer();
        int id = id();
        if (id >= 0) {
            HostCall.Result r = EntityHost.ask(EntityHost.query(id, EntityHost.Q_PDC));
            if (r.ok()) {
                byte[] bytes = r.reader().bytes();
                if (bytes.length > 0) {
                    c.copyFrom(MagnetitePersistentDataContainer.fromNbt(Nbt.decodeCompound(bytes)));
                }
            }
            MagnetitePersistentDataContainer live = c;
            c.onChange(() -> EntityHost.action(id, EntityHost.PDC,
                    live.isEmpty() ? new byte[0] : Nbt.encode(live.toNbt())));
        }
        pdc = c;
        return c;
    }

    /** Answers one common method, or SKIP when the method is not one of these. */
    @Nullable Object invoke(Object proxy, Method m, Object[] a) throws Throwable {
        // Default methods of the API already build on the abstract ones.
        if (m.isDefault()) {
            return SKIP;
        }
        Object out = entityMethods(proxy, m.getName(), a);
        if (out == SKIP && proxy instanceof LivingEntity) {
            out = livingMethods(proxy, m.getName(), a);
        }
        if (out == SKIP && proxy instanceof Mob) {
            out = mobMethods(proxy, m.getName(), a);
        }
        if (out == SKIP) {
            out = senderMethods(proxy, m.getName(), a);
        }
        return out == SKIP ? SKIP : fit(out, m.getReturnType());
    }

    @SuppressWarnings("deprecation")
    private @Nullable Object entityMethods(Object proxy, String n, Object[] a) {
        int count = a.length;
        Object arg = count > 0 ? a[0] : null;
        switch (n) {
            case "getX" -> {
                return location().getX();
            }
            case "getY" -> {
                return location().getY();
            }
            case "getZ" -> {
                return location().getZ();
            }
            case "getYaw" -> {
                return location().getYaw();
            }
            case "getPitch" -> {
                return location().getPitch();
            }
            case "getFacing" -> {
                int i = (int) Math.floor(location().getYaw() / 90.0 + 0.5) & 3;
                return switch (i) {
                    case 0 -> BlockFace.SOUTH;
                    case 1 -> BlockFace.WEST;
                    case 2 -> BlockFace.NORTH;
                    default -> BlockFace.EAST;
                };
            }
            case "setRotation" -> {
                float yaw;
                float pitch;
                if (arg instanceof io.papermc.paper.math.Angle y) {
                    io.papermc.paper.math.Angle p = (io.papermc.paper.math.Angle) a[1];
                    Location at = location();
                    yaw = y.relative() ? at.getYaw() + y.degrees() : y.degrees();
                    pitch = p.relative() ? at.getPitch() + p.degrees() : p.degrees();
                } else {
                    yaw = (Float) arg;
                    pitch = (Float) a[1];
                }
                if (!Float.isFinite(yaw) || !Float.isFinite(pitch)) {
                    throw new IllegalArgumentException("yaw or pitch not finite");
                }
                rotate(Location.normalizeYaw(yaw), Location.normalizePitch(pitch));
                return null;
            }
            case "lookAt" -> {
                if (count == 4 && arg instanceof Double) {
                    lookAt((Double) arg, (Double) a[1], (Double) a[2], (io.papermc.paper.entity.LookAnchor) a[3]);
                    return null;
                }
                return SKIP;
            }
            case "getHeight" -> {
                return dblField(EntityHost.BOX + 4) - dblField(EntityHost.BOX + 1);
            }
            case "getWidth" -> {
                return dblField(EntityHost.BOX + 3) - dblField(EntityHost.BOX);
            }
            case "getBoundingBox" -> {
                return box();
            }
            case "getPose" -> {
                Pose[] all = Pose.values();
                int id = intField(PlayerHost.POSE);
                return id >= 0 && id < all.length ? all[id] : Pose.STANDING;
            }
            case "setPose" -> {
                Pose pose = (Pose) arg;
                write(PlayerHost.POSE, pose.ordinal());
                mobFlag(EntityHost.FIXED_POSE, count > 1 && (Boolean) a[1]);
                return null;
            }
            case "hasFixedPose" -> {
                return mob(EntityHost.FIXED_POSE);
            }
            case "isSneaking" -> {
                return has(PlayerHost.SNEAKING);
            }
            case "setSneaking" -> {
                flag(PlayerHost.SNEAKING, (Boolean) arg);
                return null;
            }
            case "getPortalCooldown" -> {
                return intField(PlayerHost.PORTAL_COOLDOWN);
            }
            case "setPortalCooldown" -> {
                int ticks = (Integer) arg;
                if (ticks < 0) {
                    throw new IllegalArgumentException("Portal cooldown (" + ticks + ") must be >= 0");
                }
                write(PlayerHost.PORTAL_COOLDOWN, ticks);
                return null;
            }
            case "setTicksLived" -> {
                int ticks = (Integer) arg;
                if (ticks <= 0) {
                    throw new IllegalArgumentException("Age value (" + ticks + ") must be greater than 0");
                }
                write(PlayerHost.TICKS_LIVED, ticks);
                return null;
            }
            case "isInWater" -> {
                return has(PlayerHost.IN_WATER);
            }
            case "isInLava" -> {
                return has(PlayerHost.IN_LAVA);
            }
            case "isUnderWater" -> {
                return has(PlayerHost.UNDER_WATER);
            }
            case "isInRain" -> {
                return has(PlayerHost.IN_RAIN);
            }
            case "isInPowderedSnow" -> {
                return has(PlayerHost.IN_POWDER_SNOW);
            }
            case "isFreezeTickingLocked" -> {
                return has(PlayerHost.FREEZE_LOCKED);
            }
            case "lockFreezeTicks" -> {
                flag(PlayerHost.FREEZE_LOCKED, (Boolean) arg);
                return null;
            }
            case "isVisualFire" -> {
                return field(PlayerHost.VISUAL_FIRE) == 1;
            }
            case "getVisualFire" -> {
                long v = field(PlayerHost.VISUAL_FIRE);
                return v < 0 ? TriState.NOT_SET : TriState.byBoolean(v == 1);
            }
            case "setVisualFire" -> {
                TriState t = arg instanceof TriState s ? s : TriState.byBoolean((Boolean) arg);
                write(PlayerHost.VISUAL_FIRE, t == TriState.NOT_SET ? -1 : t == TriState.TRUE ? 1 : 0);
                return null;
            }
            case "getInvulnerableTime" -> {
                return intField(PlayerHost.NO_DAMAGE);
            }
            case "setInvulnerableTime" -> {
                write(PlayerHost.NO_DAMAGE, (Integer) arg);
                return null;
            }
            case "isMarkedInvulnerable" -> {
                return has(PlayerHost.INVULNERABLE);
            }
            case "isInvulnerableTo" -> {
                return invulnerableTo((DamageSource) arg);
            }
            case "hasNoPhysics" -> {
                return mob(EntityHost.NO_PHYSICS);
            }
            case "setNoPhysics" -> {
                mobFlag(EntityHost.NO_PHYSICS, (Boolean) arg);
                return null;
            }
            case "isPersistent" -> {
                return mob(EntityHost.PERSIST);
            }
            case "setPersistent" -> {
                mobFlag(EntityHost.PERSIST, (Boolean) arg);
                return null;
            }
            case "getDefaultGravity" -> {
                return defaultGravity(proxy);
            }
            case "getGravity" -> {
                return has(PlayerHost.NO_GRAVITY) ? 0.0 : defaultGravity(proxy);
            }
            case "getAirDrag" -> {
                return airDrag(proxy);
            }
            case "getSoundCategory" -> {
                return soundCategory(proxy);
            }
            case "soundSource" -> {
                return soundCategory(proxy).soundSource();
            }
            case "getSwimSound" -> {
                return swimSound(proxy, false);
            }
            case "getSwimSplashSound" -> {
                return swimSound(proxy, true);
            }
            case "getSwimHighSpeedSplashSound" -> {
                return Sound.ENTITY_GENERIC_SPLASH;
            }
            case "getTrackedBy", "getTrackedPlayers" -> {
                return trackedBy();
            }
            case "isTrackedBy" -> {
                return trackedBy().contains((Player) arg);
            }
            case "isVisibleByDefault" -> {
                return !HIDDEN_BY_DEFAULT.contains(owner.uuid());
            }
            case "setVisibleByDefault" -> {
                setVisibleByDefault(self(proxy), (Boolean) arg);
                return null;
            }
            case "playEffect" -> {
                EntityEffect effect = (EntityEffect) arg;
                if (effect == null || !effect.isApplicableTo(self(proxy))) {
                    throw new IllegalArgumentException(effect + " is not applicable to this entity");
                }
                act(PlayerHost.ACT_ENTITY_EVENT, effect.getData());
                return null;
            }
            case "broadcastHurtAnimation" -> {
                float dir = HURT_DIRECTION.getOrDefault(id(), 0F);
                for (Player p : castPlayers(arg)) {
                    if (p instanceof PlayerBase base && base.isOnline()) {
                        PlayerHost.client(base.id(), PlayerHost.C_HURT,
                                new Wire.Writer().i32(id()).i64(PlayerHost.bits(dir)));
                    }
                }
                return null;
            }
            case "getScheduler" -> {
                return scheduler();
            }
            case "getScoreboardEntryName" -> {
                return owner.uuid().toString();
            }
            case "teamDisplayName" -> {
                Component name = nameComponent(self(proxy));
                org.bukkit.scoreboard.Team team = Bukkit.getScoreboardManager().getMainScoreboard()
                        .getEntryTeam(owner.uuid().toString());
                if (team == null) {
                    return name;
                }
                Component inner = team.hasColor() ? name.color(team.color()) : name;
                return Component.text().append(team.prefix()).append(inner).append(team.suffix()).build();
            }
            case "isAlliedTo" -> {
                return alliedTo((Entity) arg);
            }
            case "getAdditionalAlliedRules" -> {
                return Collections.unmodifiableMap(new LinkedHashMap<>(allied()));
            }
            case "addAdditionalAlliedRule" -> {
                @SuppressWarnings("unchecked")
                Predicate<Entity> rule = (Predicate<Entity>) a[1];
                allied().put((Key) arg, rule);
                return null;
            }
            case "removeAdditionalAlliedRule" -> {
                if (arg instanceof Key k) {
                    allied().remove(k);
                } else if (arg instanceof Namespaced ns) {
                    allied().keySet().removeIf(k -> k.namespace().equals(ns.namespace()));
                }
                return null;
            }
            case "spawnAt" -> {
                if (id() >= 0) {
                    throw new IllegalStateException("Entity has already been spawned");
                }
                Location at = (Location) arg;
                return MagnetiteMob.spawn(at, owner.type()) != null;
            }
            case "getSpawnCategory" -> {
                return spawnCategory(facts().category());
            }
            case "getEntitySpawnReason" -> {
                return CreatureSpawnEvent.SpawnReason.DEFAULT;
            }
            case "fromMobSpawner" -> {
                return false;
            }
            case "getOrigin" -> {
                return null;
            }
            case "getRemovalReason" -> {
                if (self(proxy).isValid()) {
                    return null;
                }
                return self(proxy).isDead() ? io.papermc.paper.entity.RemovalReason.KILLED
                        : io.papermc.paper.entity.RemovalReason.DISCARDED;
            }
            case "getRemoveEventCause" -> {
                if (self(proxy).isValid()) {
                    return null;
                }
                return self(proxy).isDead() ? EntityRemoveEvent.Cause.DEATH : EntityRemoveEvent.Cause.PLUGIN;
            }
            case "getPickItemStack" -> {
                return pickItem(proxy);
            }
            case "getPistonMoveReaction" -> {
                return proxy instanceof ArmorStand stand && stand.isMarker() ? PistonMoveReaction.IGNORE
                        : PistonMoveReaction.MOVE;
            }
            case "getWeapon" -> {
                return proxy instanceof LivingEntity l && l.getEquipment() != null
                        ? l.getEquipment().getItemInMainHand() : ItemStack.empty();
            }
            case "getAsString" -> {
                org.bukkit.entity.EntitySnapshot snap = self(proxy).createSnapshot();
                return snap == null ? null : snap.getAsString();
            }
            case "collidesAt" -> {
                Location to = (Location) arg;
                BoundingBox b = box();
                Location at = location();
                return self(proxy).getWorld().hasCollisionsIn(b.shift(to.getX() - at.getX(), to.getY() - at.getY(),
                        to.getZ() - at.getZ()));
            }
            case "wouldCollideUsing" -> {
                return self(proxy).getWorld().hasCollisionsIn((BoundingBox) arg);
            }
            case "getNearbyEntities" -> {
                List<Entity> out = new ArrayList<>(self(proxy).getWorld().getNearbyEntities(location(), (Double) arg,
                        (Double) a[1], (Double) a[2]));
                out.removeIf(e -> e.getEntityId() == id());
                return out;
            }
            case "isInWorld" -> {
                return id() >= 0 && self(proxy).isValid();
            }
            case "isTicking" -> {
                return id() >= 0 && self(proxy).isValid() && ticking();
            }
            case "teleportAsync" -> {
                Location to = (Location) arg;
                return CompletableFuture.completedFuture(self(proxy).teleport(to));
            }
            case "getLastDamageCause" -> {
                return LAST_CAUSE.get(id());
            }
            case "setLastDamageCause" -> {
                if (arg == null) {
                    LAST_CAUSE.remove(id());
                    return null;
                }
                EntityDamageEvent event = (EntityDamageEvent) arg;
                LAST_CAUSE.put(id(), event);
                // The hit also goes to the combat tracker, like recordDamage.
                if (proxy instanceof LivingEntity living && id() >= 0) {
                    COMBAT.computeIfAbsent(id(), k -> new MobCombat()).record(living, event.getDamageSource(),
                            (float) event.getFinalDamage());
                }
                return null;
            }
            case "getPersistentDataContainer" -> {
                return pdc();
            }
            case "getFrictionState" -> {
                return FRICTION.getOrDefault(owner.uuid(), TriState.NOT_SET);
            }
            case "setFrictionState" -> {
                FRICTION.put(owner.uuid(), (TriState) arg);
                return null;
            }
            case "hasMetadata" -> {
                return METADATA.hasMetadata(self(proxy), (String) arg);
            }
            case "getMetadata" -> {
                return METADATA.getMetadata(self(proxy), (String) arg);
            }
            case "setMetadata" -> {
                METADATA.setMetadata(self(proxy), (String) arg, (MetadataValue) a[1]);
                return null;
            }
            case "removeMetadata" -> {
                METADATA.removeMetadata(self(proxy), (String) arg, (Plugin) a[1]);
                return null;
            }
            case "getData", "getDataOrDefault", "hasData" -> {
                return dataComponent(proxy, n, a);
            }
            default -> {
                return SKIP;
            }
        }
    }

    @SuppressWarnings("unchecked")
    private static Collection<Player> castPlayers(@Nullable Object arg) {
        return arg == null ? List.of() : (Collection<Player>) arg;
    }

    private void rotate(float yaw, float pitch) {
        act(EntityHost.ROTATE, EntityHost.bits(yaw), EntityHost.bits(pitch));
    }

    private void lookAt(double x, double y, double z, io.papermc.paper.entity.LookAnchor anchor) {
        Location from = location();
        double fromY = anchor == io.papermc.paper.entity.LookAnchor.EYES ? from.getY() + eyeHeight() : from.getY();
        double dx = x - from.getX();
        double dy = y - fromY;
        double dz = z - from.getZ();
        double flat = Math.sqrt(dx * dx + dz * dz);
        float pitch = (float) -Math.toDegrees(Math.atan2(dy, flat));
        float yaw = (float) Math.toDegrees(Math.atan2(dz, dx)) - 90.0F;
        rotate(Location.normalizeYaw(yaw), Location.normalizePitch(pitch));
    }

    private BoundingBox box() {
        long[] r = record();
        int b = EntityHost.BOX;
        if (r[b] == 0 && r[b + 3] == 0 && r[b + 4] == 0) {
            Location at = location();
            return new BoundingBox(at.getX(), at.getY(), at.getZ(), at.getX(), at.getY(), at.getZ());
        }
        return new BoundingBox(EntityHost.dbl(r[b]), EntityHost.dbl(r[b + 1]), EntityHost.dbl(r[b + 2]),
                EntityHost.dbl(r[b + 3]), EntityHost.dbl(r[b + 4]), EntityHost.dbl(r[b + 5]));
    }

    /** The eye height of the entity, scaled for babies and the scale attribute. */
    double eyeHeight() {
        return dblField(EntityHost.EYE);
    }

    private boolean invulnerableTo(DamageSource source) {
        Entity by = source.getCausingEntity();
        boolean creative = by instanceof Player p && p.getGameMode() == org.bukkit.GameMode.CREATIVE;
        HostCall.Result r = id() < 0 ? null
                : EntityHost.ask(EntityHost.query(id(), EntityHost.Q_INVULNERABLE_TO)
                        .text(source.getDamageType().getKey().toString()).i32(creative ? 1 : 0));
        return r != null && r.ok() && r.reader().i32() != 0;
    }

    private double defaultGravity(Object proxy) {
        if (proxy instanceof LivingEntity living) {
            AttributeInstance gravity = living.getAttribute(Attribute.GRAVITY);
            return gravity != null ? gravity.getValue() : 0.08;
        }
        return 0.0;
    }

    private float airDrag(Object proxy) {
        if (!(proxy instanceof LivingEntity living)) {
            return 0.98F;
        }
        // Like LivingEntity getAirDrag, flyers that move in every direction keep less.
        EntityType type = owner.type();
        boolean omni = type == EntityType.BEE || type == EntityType.PARROT;
        float base = omni ? 0.91F : 0.98F;
        Attribute modifier = Registry.ATTRIBUTE.get(NamespacedKey.minecraft("air_drag_modifier"));
        AttributeInstance inst = modifier == null ? null : living.getAttribute(modifier);
        double mod = inst == null ? 1.0 : inst.getValue();
        return (float) Math.max(0, Math.min(1, 1.0F - (1.0F - base) * mod));
    }

    private SoundCategory soundCategory(Object proxy) {
        // Like getSoundSource, monsters and a few others are hostile.
        EntityType type = owner.type();
        if (type == EntityType.RABBIT) {
            try {
                return ((org.bukkit.entity.Rabbit) proxy).getRabbitType()
                        == org.bukkit.entity.Rabbit.Type.THE_KILLER_BUNNY ? SoundCategory.HOSTILE : SoundCategory.NEUTRAL;
            } catch (UnsupportedOperationException e) {
                return SoundCategory.NEUTRAL;
            }
        }
        boolean hostile = proxy instanceof Monster || type == EntityType.ENDER_DRAGON || type == EntityType.GHAST
                || type == EntityType.HOGLIN || type == EntityType.PHANTOM || type == EntityType.SHULKER
                || type == EntityType.SLIME || type == EntityType.MAGMA_CUBE;
        return hostile ? SoundCategory.HOSTILE : SoundCategory.NEUTRAL;
    }

    private Sound swimSound(Object proxy, boolean splash) {
        EntityType type = owner.type();
        String key = switch (type.getKey().getKey()) {
            case "axolotl" -> splash ? "entity.axolotl.splash" : "entity.axolotl.swim";
            case "dolphin" -> splash ? "entity.dolphin.splash" : "entity.dolphin.swim";
            case "turtle" -> splash ? "" : "entity.turtle.swim";
            case "drowned" -> splash ? "entity.hostile.splash" : "entity.drowned.swim";
            case "zombie_nautilus" -> splash ? "" : "entity.zombie_nautilus.swim";
            case "nautilus" -> splash ? ""
                    : proxy instanceof org.bukkit.entity.Ageable ag && !ag.isAdult()
                            ? "entity.baby_nautilus.swim" : "entity.nautilus.swim";
            case "cod", "salmon", "pufferfish", "tropical_fish" -> splash ? "" : "entity.fish.swim";
            case "hoglin" -> splash ? "entity.hostile.splash" : "entity.hostile.swim";
            default -> proxy instanceof Monster ? splash ? "entity.hostile.splash" : "entity.hostile.swim" : "";
        };
        return sound(key.isEmpty() ? "" : "minecraft:" + key,
                splash ? Sound.ENTITY_GENERIC_SPLASH : Sound.ENTITY_GENERIC_SWIM);
    }

    private Set<Player> trackedBy() {
        Set<Player> out = new LinkedHashSet<>();
        if (id() < 0) {
            return out;
        }
        HostCall.Result r = EntityHost.ask(EntityHost.query(id(), EntityHost.Q_TRACKERS));
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                if (entity(in.i32()) instanceof Player p) {
                    out.add(p);
                }
            }
        }
        return out;
    }

    private void setVisibleByDefault(Entity self, boolean visible) {
        UUID uuid = owner.uuid();
        boolean now = !HIDDEN_BY_DEFAULT.contains(uuid);
        if (now == visible) {
            return;
        }
        if (visible) {
            HIDDEN_BY_DEFAULT.remove(uuid);
        } else {
            HIDDEN_BY_DEFAULT.add(uuid);
        }
        // Like CraftEntity, every online player resets to the new default.
        Plugin any = Bukkit.getPluginManager().getPlugins().length > 0 ? Bukkit.getPluginManager().getPlugins()[0]
                : null;
        if (any == null) {
            return;
        }
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (visible) {
                p.showEntity(any, self);
            } else {
                p.hideEntity(any, self);
            }
        }
    }

    private MagnetiteEntityScheduler scheduler() {
        // Like the Paper entity scheduler, a delay counts scheduler ticks from the last one that ran.
        long start = ranTick == Long.MIN_VALUE ? Native.currentTick() : ranTick;
        return SCHEDULERS.computeIfAbsent(id(), k -> new MagnetiteEntityScheduler(start));
    }

    private Map<Key, Predicate<Entity>> allied() {
        return ALLIED.computeIfAbsent(owner.uuid(), k -> new ConcurrentHashMap<>());
    }

    private boolean alliedTo(Entity other) {
        Map<Key, Predicate<Entity>> rules = ALLIED.get(owner.uuid());
        if (rules != null) {
            for (Predicate<Entity> rule : rules.values()) {
                if (rule.test(other)) {
                    return true;
                }
            }
        }
        // Like Entity isAlliedTo, teammates on the main scoreboard are allies.
        org.bukkit.scoreboard.Scoreboard board = Bukkit.getScoreboardManager().getMainScoreboard();
        String otherEntry = other instanceof Player p ? p.getName() : other.getUniqueId().toString();
        org.bukkit.scoreboard.Team mine = board.getEntryTeam(owner.uuid().toString());
        org.bukkit.scoreboard.Team theirs = board.getEntryTeam(otherEntry);
        return mine != null && theirs != null && mine.getName().equals(theirs.getName());
    }

    private static Component nameComponent(Entity self) {
        Component custom = self.customName();
        return custom != null ? custom : Component.translatable(self.getType().translationKey());
    }

    private ItemStack pickItem(Object proxy) {
        // Like Mob getPickResult, the spawn egg of the type, and the item of an armor stand.
        if (proxy instanceof ArmorStand) {
            return new ItemStack(Material.ARMOR_STAND);
        }
        Material egg = Material.matchMaterial(owner.type().getKey().getKey() + "_spawn_egg");
        return egg == null ? ItemStack.empty() : new ItemStack(egg);
    }

    private boolean ticking() {
        // Like isPositionEntityTicking, a player within the simulation distance keeps it ticking.
        Location at = location();
        World w = at.getWorld();
        if (w == null || !w.isChunkLoaded(at.getBlockX() >> 4, at.getBlockZ() >> 4)) {
            return false;
        }
        int reach = Bukkit.getServer().getSimulationDistance();
        int cx = at.getBlockX() >> 4;
        int cz = at.getBlockZ() >> 4;
        for (Player p : w.getPlayers()) {
            Location pl = p.getLocation();
            if (Math.abs((pl.getBlockX() >> 4) - cx) <= reach && Math.abs((pl.getBlockZ() >> 4) - cz) <= reach) {
                return true;
            }
        }
        return false;
    }

    private @Nullable Object dataComponent(Object proxy, String n, Object[] a) {
        // Entities expose their custom name as a data component, like Entity get.
        Object type = a[0];
        boolean name = type == io.papermc.paper.datacomponent.DataComponentTypes.CUSTOM_NAME;
        Component value = name ? self(proxy).customName() : null;
        return switch (n) {
            case "hasData" -> value != null;
            case "getDataOrDefault" -> value != null ? value : a[1];
            default -> value;
        };
    }

    // Living entities

    @SuppressWarnings({"deprecation", "removal"})
    private @Nullable Object livingMethods(Object proxy, String n, Object[] a) {
        int count = a.length;
        Object arg = count > 0 ? a[0] : null;
        LivingEntity self = (LivingEntity) proxy;
        switch (n) {
            case "getEyeHeight" -> {
                return eyeHeight();
            }
            case "getAbsorptionAmount" -> {
                return dblField(PlayerHost.ABSORPTION);
            }
            case "setAbsorptionAmount" -> {
                double amount = (Double) arg;
                if (!(amount >= 0) || !Double.isFinite(amount)) {
                    throw new IllegalArgumentException("amount < 0 or non finite");
                }
                // Clamped to the max absorption like LivingEntity setAbsorptionAmount, queued attribute writes included.
                AttributeInstance max = self.getAttribute(Attribute.MAX_ABSORPTION);
                double cap = max == null ? 0 : Math.max(0, max.getValue());
                write(PlayerHost.ABSORPTION, EntityHost.bits(Math.min(amount, cap)));
                return null;
            }
            case "heal" -> {
                double amount = (Double) arg;
                if (!(amount > 0)) {
                    throw new IllegalArgumentException("Amount must be greater than 0");
                }
                EntityRegainHealthEvent.RegainReason reason = count > 1
                        ? (EntityRegainHealthEvent.RegainReason) a[1] : EntityRegainHealthEvent.RegainReason.CUSTOM;
                act(PlayerHost.ACT_HEAL, reason.name().getBytes(java.nio.charset.StandardCharsets.UTF_8),
                        EntityHost.bits(amount));
                return null;
            }
            case "kill" -> {
                self.damage(Float.MAX_VALUE, (DamageSource) arg);
                return null;
            }
            case "setMaxHealth" -> {
                double health = (Double) arg;
                if (!(health > 0)) {
                    throw new IllegalArgumentException("Max health amount (" + health + ") must be greater than 0");
                }
                AttributeInstance max = self.getAttribute(Attribute.MAX_HEALTH);
                if (max != null) {
                    max.setBaseValue(health);
                }
                if (self.getHealth() > health) {
                    self.setHealth(health);
                }
                return null;
            }
            case "resetMaxHealth" -> {
                AttributeInstance max = self.getAttribute(Attribute.MAX_HEALTH);
                if (max != null) {
                    max.setBaseValue(max.getDefaultValue());
                }
                return null;
            }
            case "registerAttribute" -> {
                // Every attribute of the type is always there, like the vanilla attribute supplier.
                if (self.getAttribute((Attribute) arg) == null) {
                    throw new IllegalArgumentException(owner.type() + " cannot hold " + ((Attribute) arg).getKey());
                }
                return null;
            }
            case "getKiller" -> {
                return entity(field(PlayerHost.KILLER)) instanceof Player p ? p : null;
            }
            case "setKiller" -> {
                write(PlayerHost.KILLER, arg == null ? -1 : ((Player) arg).getEntityId());
                return null;
            }
            case "getRemainingAir" -> {
                return intField(PlayerHost.AIR);
            }
            case "setRemainingAir" -> {
                write(PlayerHost.AIR, (Integer) arg);
                return null;
            }
            case "getMaximumAir" -> {
                return intField(PlayerHost.MAX_AIR);
            }
            case "setMaximumAir" -> {
                write(PlayerHost.MAX_AIR, (Integer) arg);
                return null;
            }
            case "getNoDamageTicks" -> {
                return intField(PlayerHost.NO_DAMAGE);
            }
            case "setNoDamageTicks" -> {
                write(PlayerHost.NO_DAMAGE, (Integer) arg);
                return null;
            }
            case "getMaximumNoDamageTicks" -> {
                return intField(PlayerHost.MAX_NO_DAMAGE);
            }
            case "setMaximumNoDamageTicks" -> {
                write(PlayerHost.MAX_NO_DAMAGE, (Integer) arg);
                return null;
            }
            case "getLastDamage" -> {
                return dblField(PlayerHost.LAST_DAMAGE);
            }
            case "setLastDamage" -> {
                write(PlayerHost.LAST_DAMAGE, EntityHost.bits((Double) arg));
                return null;
            }
            case "getNoActionTicks" -> {
                return intField(EntityHost.NO_ACTION);
            }
            case "setNoActionTicks" -> {
                write(EntityHost.NO_ACTION, (Integer) arg);
                return null;
            }
            case "getArrowsInBody" -> {
                return intField(PlayerHost.ARROWS);
            }
            case "setArrowsInBody" -> {
                int arrows = (Integer) arg;
                if (arrows < 0) {
                    throw new IllegalArgumentException("New arrow amount must be >= 0");
                }
                write(PlayerHost.ARROWS, arrows);
                return null;
            }
            case "getArrowCooldown" -> {
                return intField(PlayerHost.ARROW_TIMER);
            }
            case "setArrowCooldown" -> {
                write(PlayerHost.ARROW_TIMER, (Integer) arg);
                return null;
            }
            case "getBeeStingersInBody" -> {
                return intField(PlayerHost.STINGERS);
            }
            case "setBeeStingersInBody" -> {
                int stingers = (Integer) arg;
                if (stingers < 0) {
                    throw new IllegalArgumentException("New bee stinger amount must be >= 0");
                }
                write(PlayerHost.STINGERS, stingers);
                return null;
            }
            case "getBeeStingerCooldown" -> {
                return intField(PlayerHost.STINGER_TIMER);
            }
            case "setBeeStingerCooldown" -> {
                write(PlayerHost.STINGER_TIMER, (Integer) arg);
                return null;
            }
            case "getBodyYaw" -> {
                return (float) dblField(PlayerHost.BODY_YAW);
            }
            case "setBodyYaw" -> {
                write(PlayerHost.BODY_YAW, EntityHost.bits((Float) arg));
                return null;
            }
            case "getCanPickupItems" -> {
                return has(PlayerHost.CAN_PICKUP);
            }
            case "setCanPickupItems" -> {
                flag(PlayerHost.CAN_PICKUP, (Boolean) arg);
                return null;
            }
            case "isCollidable" -> {
                return has(PlayerHost.COLLIDABLE);
            }
            case "setCollidable" -> {
                flag(PlayerHost.COLLIDABLE, (Boolean) arg);
                return null;
            }
            case "getCollidableExemptions" -> {
                return EXEMPTIONS.computeIfAbsent(owner.uuid(), k -> ConcurrentHashMap.newKeySet());
            }
            case "isGliding" -> {
                return has(PlayerHost.GLIDING);
            }
            case "setGliding" -> {
                flag(PlayerHost.GLIDING, (Boolean) arg);
                return null;
            }
            case "isSwimming" -> {
                return has(PlayerHost.SWIMMING);
            }
            case "setSwimming" -> {
                flag(PlayerHost.SWIMMING, (Boolean) arg);
                return null;
            }
            case "isRiptiding" -> {
                return has(PlayerHost.RIPTIDE);
            }
            case "setRiptiding" -> {
                flag(PlayerHost.RIPTIDE, (Boolean) arg);
                return null;
            }
            case "isClimbing" -> {
                return has(PlayerHost.CLIMBING);
            }
            case "isSleeping" -> {
                return intField(PlayerHost.POSE) == Pose.SLEEPING.ordinal();
            }
            case "isJumping" -> {
                return mob(EntityHost.JUMPING);
            }
            case "setJumping" -> {
                mobFlag(EntityHost.JUMPING, (Boolean) arg);
                return null;
            }
            case "getForwardsMovement" -> {
                return (float) dblField(EntityHost.FORWARD);
            }
            case "getSidewaysMovement" -> {
                return (float) dblField(EntityHost.SIDEWAYS);
            }
            case "getUpwardsMovement" -> {
                return 0F;
            }
            case "getHurtDirection" -> {
                return HURT_DIRECTION.getOrDefault(id(), 0F);
            }
            case "setHurtDirection" -> {
                HURT_DIRECTION.put(id(), (Float) arg);
                return null;
            }
            case "attack" -> {
                Entity target = (Entity) arg;
                if (target.getEntityId() == id()) {
                    throw new IllegalArgumentException("Cannot attack self");
                }
                act(PlayerHost.ACT_ATTACK, target.getEntityId());
                return null;
            }
            case "knockback" -> {
                double strength = (Double) arg;
                if (strength <= 0) {
                    throw new IllegalArgumentException("Knockback strength must be > 0");
                }
                act(PlayerHost.ACT_KNOCKBACK, EntityHost.bits(strength), EntityHost.bits((Double) a[1]),
                        EntityHost.bits((Double) a[2]));
                return null;
            }
            case "playHurtAnimation" -> {
                act(PlayerHost.ACT_HURT_ANIMATION, EntityHost.bits((Float) arg));
                return null;
            }
            case "playPickupItemAnimation" -> {
                act(PlayerHost.ACT_PICKUP_ANIMATION, ((Entity) arg).getEntityId(), (Integer) a[1]);
                return null;
            }
            case "swingMainHand" -> {
                act(PlayerHost.ACT_SWING, 0);
                return null;
            }
            case "swingOffHand" -> {
                act(PlayerHost.ACT_SWING, 1);
                return null;
            }
            case "swingHand" -> {
                EquipmentSlot hand = (EquipmentSlot) arg;
                if (hand != EquipmentSlot.HAND && hand != EquipmentSlot.OFF_HAND) {
                    throw new IllegalArgumentException("Expected a hand slot, got " + hand);
                }
                act(PlayerHost.ACT_SWING, hand == EquipmentSlot.HAND ? 0 : 1);
                return null;
            }
            case "broadcastSlotBreak" -> {
                int slot = slotIndex((EquipmentSlot) arg);
                if (count == 1) {
                    act(PlayerHost.ACT_SLOT_BREAK, slot, 0);
                    return null;
                }
                Collection<Player> players = castPlayers(a[1]);
                long[] args = new long[players.size() + 2];
                args[0] = slot;
                args[1] = 1;
                int i = 2;
                for (Player p : players) {
                    args[i++] = p.getEntityId();
                }
                act(PlayerHost.ACT_SLOT_BREAK, args);
                return null;
            }
            case "damageItemStack" -> {
                if (arg instanceof EquipmentSlot slot) {
                    act(PlayerHost.ACT_DAMAGE_ITEM, slotIndex(slot), (Integer) a[1]);
                    return null;
                }
                return dev.magnetite.bridge.inventory.ItemOps.damage((ItemStack) arg, (Integer) a[1]);
            }
            case "hasActiveItem", "isHandRaised" -> {
                return mob(EntityHost.USING_ITEM);
            }
            case "getActiveItemHand" -> {
                return mob(EntityHost.OFFHAND_USE) ? EquipmentSlot.OFF_HAND : EquipmentSlot.HAND;
            }
            case "getActiveItem" -> {
                if (!mob(EntityHost.USING_ITEM) || self.getEquipment() == null) {
                    return ItemStack.empty();
                }
                return mob(EntityHost.OFFHAND_USE) ? self.getEquipment().getItemInOffHand()
                        : self.getEquipment().getItemInMainHand();
            }
            case "getItemInUse" -> {
                ItemStack item = mob(EntityHost.USING_ITEM) && self.getEquipment() != null
                        ? mob(EntityHost.OFFHAND_USE) ? self.getEquipment().getItemInOffHand()
                                : self.getEquipment().getItemInMainHand()
                        : ItemStack.empty();
                return item.isEmpty() ? null : item;
            }
            case "getActiveItemRemainingTime", "getActiveItemUsedTime", "getItemInUseTicks" -> {
                return 0;
            }
            case "setActiveItemRemainingTime", "setItemInUseTicks" -> {
                if ((Integer) arg < 0 && n.equals("setActiveItemRemainingTime")) {
                    throw new IllegalArgumentException("ticks must be >= 0");
                }
                return null;
            }
            case "startUsingItem" -> {
                EquipmentSlot hand = (EquipmentSlot) arg;
                if (hand != EquipmentSlot.HAND && hand != EquipmentSlot.OFF_HAND) {
                    throw new IllegalArgumentException("hand may only be HAND or OFF_HAND");
                }
                act(PlayerHost.ACT_USE_START, hand == EquipmentSlot.HAND ? 0 : 1);
                return null;
            }
            case "clearActiveItem" -> {
                act(PlayerHost.ACT_USE_STOP);
                return null;
            }
            case "completeUsingActiveItem" -> {
                act(PlayerHost.ACT_USE_COMPLETE);
                return null;
            }
            case "canUseEquipmentSlot" -> {
                return canUseSlot((EquipmentSlot) arg);
            }
            case "canBreatheUnderwater" -> {
                return tagged("can_breathe_under_water", owner.type());
            }
            case "getCategory" -> {
                EntityType type = owner.type();
                if (tagged("undead", type)) {
                    return EntityCategory.UNDEAD;
                }
                if (tagged("arthropod", type)) {
                    return EntityCategory.ARTHROPOD;
                }
                if (tagged("illager", type)) {
                    return EntityCategory.ILLAGER;
                }
                return tagged("aquatic", type) ? EntityCategory.WATER : EntityCategory.NONE;
            }
            case "getHurtSound" -> {
                return sound(facts().hurt());
            }
            case "getDeathSound" -> {
                return sound(facts().death());
            }
            case "getFallDamageSound" -> {
                return (Integer) arg > 4 ? Sound.ENTITY_GENERIC_BIG_FALL : Sound.ENTITY_GENERIC_SMALL_FALL;
            }
            case "getFallDamageSoundSmall" -> {
                return Sound.ENTITY_GENERIC_SMALL_FALL;
            }
            case "getFallDamageSoundBig" -> {
                return Sound.ENTITY_GENERIC_BIG_FALL;
            }
            case "getDrinkingSound" -> {
                return Sound.ENTITY_GENERIC_DRINK;
            }
            case "getEatingSound" -> {
                return Sound.ENTITY_GENERIC_EAT;
            }
            case "getSoundVolume" -> {
                return facts().volume();
            }
            case "getSoundPitch" -> {
                // Like getVoicePitch, babies speak higher.
                java.util.concurrent.ThreadLocalRandom rng = java.util.concurrent.ThreadLocalRandom.current();
                float spread = (rng.nextFloat() - rng.nextFloat()) * 0.2F;
                boolean baby = self instanceof org.bukkit.entity.Ageable ag && !ag.isAdult();
                return spread + (baby ? 1.5F : 1.0F);
            }
            case "setLeashHolder" -> {
                return setLeashHolder(self, (Entity) arg);
            }
            case "getTargetBlockExact" -> {
                return Sight.targetBlockExact(self, (Integer) arg,
                        count > 1 ? (FluidCollisionMode) a[1] : FluidCollisionMode.NEVER);
            }
            case "getTargetBlockFace" -> {
                FluidCollisionMode fluids = a[1] instanceof FluidCollisionMode f ? f
                        : Sight.fluid((com.destroystokyo.paper.block.TargetBlockInfo.FluidMode) a[1]);
                return Sight.targetBlockFace(self, (Integer) arg, fluids);
            }
            case "getTargetBlock" -> {
                if (arg instanceof Integer reach) {
                    return Sight.targetBlockExact(self, reach,
                            Sight.fluid((com.destroystokyo.paper.block.TargetBlockInfo.FluidMode) a[1]));
                }
                @SuppressWarnings("unchecked")
                Set<Material> transparent = (Set<Material>) arg;
                return Sight.targetBlock(self, transparent, (Integer) a[1]);
            }
            case "getTargetBlockInfo" -> {
                return Sight.targetBlockInfo(self, (Integer) arg,
                        (com.destroystokyo.paper.block.TargetBlockInfo.FluidMode) a[1]);
            }
            case "getLineOfSight", "getLastTwoTargetBlocks" -> {
                @SuppressWarnings("unchecked")
                Set<Material> transparent = (Set<Material>) arg;
                return n.equals("getLineOfSight") ? Sight.lineOfSight(self, transparent, (Integer) a[1], 0)
                        : Sight.lastTwoTargetBlocks(self, transparent, (Integer) a[1]);
            }
            case "rayTraceBlocks" -> {
                return Sight.rayTraceBlocks(self, (Double) arg,
                        count > 1 ? (FluidCollisionMode) a[1] : FluidCollisionMode.NEVER);
            }
            case "rayTraceEntities" -> {
                return Sight.rayTraceEntities(self, (Integer) arg, count > 1 && (Boolean) a[1]);
            }
            case "getTargetEntity" -> {
                return Sight.targetEntity(self, (Integer) arg, count > 1 && (Boolean) a[1]);
            }
            case "getTargetEntityInfo" -> {
                return Sight.targetEntityInfo(self, (Integer) arg, count > 1 && (Boolean) a[1]);
            }
            case "hasLineOfSight" -> {
                return arg instanceof Location loc ? Sight.hasLineOfSight(self, loc)
                        : Sight.hasLineOfSight(self, (Entity) arg);
            }
            case "launchProjectile" -> {
                @SuppressWarnings("unchecked")
                Class<? extends org.bukkit.entity.Projectile> type = (Class<? extends org.bukkit.entity.Projectile>) arg;
                Vector velocity = count > 1 ? (Vector) a[1] : null;
                @SuppressWarnings("unchecked")
                java.util.function.Consumer<org.bukkit.entity.Projectile> function = count > 2
                        ? (java.util.function.Consumer<org.bukkit.entity.Projectile>) a[2] : null;
                return Launcher.launch(self, type, velocity, function);
            }
            case "getWaypointColor" -> {
                int rgb = (Integer) waypoint()[0];
                return rgb < 0 ? null : org.bukkit.Color.fromRGB(rgb & 0xFFFFFF);
            }
            case "setWaypointColor" -> {
                org.bukkit.Color color = (org.bukkit.Color) arg;
                waypoint(color == null ? -1 : color.asRGB(), (String) waypoint()[1]);
                return null;
            }
            case "getWaypointStyle" -> {
                String style = (String) waypoint()[1];
                return Key.key(style.isEmpty() ? "minecraft:default" : style);
            }
            case "setWaypointStyle" -> {
                Key key = (Key) arg;
                String style = key == null || key.asString().equals("minecraft:default") ? "" : key.asString();
                waypoint((Integer) waypoint()[0], style);
                return null;
            }
            case "getCombatTracker" -> {
                return COMBAT.computeIfAbsent(id(), k -> new MobCombat()).view(self);
            }
            case "getMemory" -> {
                // Only brains hold memories, and plugins see none of them yet.
                return null;
            }
            case "setMemory" -> {
                return null;
            }
            default -> {
                return SKIP;
            }
        }
    }

    // The locator bar icon color and style of the entity, minus one and empty when unset.
    private Object[] waypoint() {
        HostCall.Result r = id() < 0 ? null : EntityHost.ask(EntityHost.query(id(), EntityHost.Q_WAYPOINT));
        if (r == null || !r.ok()) {
            return new Object[] {-1, ""};
        }
        Wire.Reader in = r.reader();
        return new Object[] {in.i32(), in.text()};
    }

    private void waypoint(int color, String style) {
        act(EntityHost.WAYPOINT, style.getBytes(java.nio.charset.StandardCharsets.UTF_8), color);
    }

    private static int slotIndex(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> 0;
            case OFF_HAND -> 1;
            case FEET -> 2;
            case LEGS -> 3;
            case CHEST -> 4;
            case HEAD -> 5;
            default -> 6;
        };
    }

    private boolean canUseSlot(EquipmentSlot slot) {
        // Like canUseSlot, a body slot on animals that wear armor and a saddle on rideable ones.
        String key = owner.type().getKey().getKey();
        return switch (slot) {
            case BODY -> switch (key) {
                case "horse", "wolf", "llama", "trader_llama", "happy_ghast", "nautilus", "zombie_nautilus",
                        "zombie_horse", "skeleton_horse", "camel", "camel_husk" -> true;
                default -> false;
            };
            case SADDLE -> switch (key) {
                case "horse", "donkey", "mule", "pig", "strider", "camel", "camel_husk", "skeleton_horse",
                        "zombie_horse", "nautilus", "zombie_nautilus" -> true;
                default -> false;
            };
            default -> owner.type() != EntityType.ARMOR_STAND || slot != EquipmentSlot.BODY;
        };
    }

    private static SpawnCategory spawnCategory(String category) {
        return switch (category) {
            case "monster" -> SpawnCategory.MONSTER;
            case "creature" -> SpawnCategory.ANIMAL;
            case "ambient" -> SpawnCategory.AMBIENT;
            case "axolotls" -> SpawnCategory.AXOLOTL;
            case "underground_water_creature" -> SpawnCategory.WATER_UNDERGROUND_CREATURE;
            case "water_creature" -> SpawnCategory.WATER_ANIMAL;
            case "water_ambient" -> SpawnCategory.WATER_AMBIENT;
            default -> SpawnCategory.MISC;
        };
    }

    private boolean setLeashHolder(LivingEntity self, @Nullable Entity holder) {
        // Like CraftLivingEntity setLeashHolder, only mobs take a lead and never withers.
        if (!(self instanceof Mob) || owner.type() == EntityType.WITHER) {
            return false;
        }
        if (holder == null) {
            if (!self.isLeashed()) {
                return false;
            }
            act(EntityHost.LEASH, -1);
            return true;
        }
        if (holder.isDead()) {
            return false;
        }
        act(EntityHost.LEASH, holder.getEntityId());
        return true;
    }

    // Mobs

    private @Nullable Object mobMethods(Object proxy, String n, Object[] a) {
        int count = a.length;
        Object arg = count > 0 ? a[0] : null;
        switch (n) {
            case "getPathfinder" -> {
                MobPathfinder p = pathfinder;
                if (p == null) {
                    p = new MobPathfinder((Mob) proxy, id());
                    pathfinder = p;
                }
                return p;
            }
            case "isAware" -> {
                return mob(EntityHost.AWARE);
            }
            case "setAware" -> {
                mobFlag(EntityHost.AWARE, (Boolean) arg);
                return null;
            }
            case "isAggressive" -> {
                return mob(EntityHost.AGGRESSIVE);
            }
            case "setAggressive" -> {
                mobFlag(EntityHost.AGGRESSIVE, (Boolean) arg);
                return null;
            }
            case "isLeftHanded" -> {
                return mob(EntityHost.LEFT_HANDED);
            }
            case "setLeftHanded" -> {
                mobFlag(EntityHost.LEFT_HANDED, (Boolean) arg);
                return null;
            }
            case "isPersistenceRequired" -> {
                return mob(EntityHost.PERSISTENCE_REQUIRED);
            }
            case "setPersistenceRequired" -> {
                mobFlag(EntityHost.PERSISTENCE_REQUIRED, (Boolean) arg);
                return null;
            }
            case "isInDaylight" -> {
                HostCall.Result r = id() < 0 ? null : EntityHost.ask(EntityHost.query(id(), EntityHost.Q_DAYLIGHT));
                return r != null && r.ok() && r.reader().i32() != 0;
            }
            case "getAmbientSound" -> {
                return sound(facts().ambient());
            }
            case "getPossibleExperienceReward" -> {
                return facts().xp();
            }
            case "getHeadRotationSpeed" -> {
                return switch (owner.type().getKey().getKey()) {
                    case "frog" -> 35;
                    case "breeze" -> 25;
                    default -> 10;
                };
            }
            case "getMaxHeadPitch" -> {
                return switch (owner.type().getKey().getKey()) {
                    case "axolotl", "dolphin" -> 1;
                    case "slime", "magma_cube", "sulfur_cube" -> 0;
                    case "guardian", "elder_guardian", "shulker" -> 180;
                    case "wolf" -> proxy instanceof org.bukkit.entity.Sittable s && s.isSitting() ? 20 : 40;
                    default -> 40;
                };
            }
            case "getDespawnInPeacefulOverride" -> {
                long v = field(EntityHost.PEACEFUL);
                return v < 0 ? TriState.NOT_SET : TriState.byBoolean(v == 1);
            }
            case "setDespawnInPeacefulOverride" -> {
                TriState t = (TriState) arg;
                write(EntityHost.PEACEFUL, t == TriState.NOT_SET ? -1 : t == TriState.TRUE ? 1 : 0);
                return null;
            }
            case "shouldDespawnInPeaceful" -> {
                long v = field(EntityHost.PEACEFUL);
                if (v >= 0) {
                    return v == 1;
                }
                // Like Mob shouldDespawnInPeaceful, monsters and a few hostile mobs go.
                return proxy instanceof Monster || proxy instanceof org.bukkit.entity.Slime
                        || proxy instanceof org.bukkit.entity.Ghast || proxy instanceof org.bukkit.entity.Phantom
                        || proxy instanceof org.bukkit.entity.Shulker || proxy instanceof org.bukkit.entity.Hoglin;
            }
            case "lookAt" -> {
                double x;
                double y;
                double z;
                int rest;
                if (arg instanceof Location loc) {
                    x = loc.getX();
                    y = loc.getY();
                    z = loc.getZ();
                    rest = 1;
                } else if (arg instanceof Entity e) {
                    Location loc = e instanceof LivingEntity l ? l.getEyeLocation() : e.getLocation();
                    x = loc.getX();
                    y = loc.getY();
                    z = loc.getZ();
                    rest = 1;
                } else {
                    x = (Double) arg;
                    y = (Double) a[1];
                    z = (Double) a[2];
                    rest = 3;
                }
                Mob self = (Mob) proxy;
                float yawSpeed = count > rest ? (Float) a[rest] : self.getHeadRotationSpeed();
                float pitchSpeed = count > rest ? (Float) a[rest + 1] : self.getMaxHeadPitch();
                act(EntityHost.LOOK_AT, EntityHost.bits(x), EntityHost.bits(y), EntityHost.bits(z),
                        EntityHost.bits(yawSpeed), EntityHost.bits(pitchSpeed));
                return null;
            }
            case "getLootTable" -> {
                String table = facts().lootTable();
                String key = table.isEmpty() ? "minecraft:entities/" + owner.type().getKey().getKey() : table;
                NamespacedKey k = NamespacedKey.fromString(key);
                return k == null ? null : Bukkit.getLootTable(k);
            }
            case "setLootTable" -> {
                org.bukkit.loot.LootTable table = (org.bukkit.loot.LootTable) arg;
                long seed = count > 1 ? (Long) a[1] : field(EntityHost.LOOT_SEED);
                byte[] key = table == null ? new byte[0]
                        : table.getKey().toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
                act(EntityHost.LOOT_TABLE, key, table == null ? 0 : seed);
                return null;
            }
            case "getSeed" -> {
                return field(EntityHost.LOOT_SEED);
            }
            case "setSeed" -> {
                write(EntityHost.LOOT_SEED, (Long) arg);
                return null;
            }
            default -> {
                return SKIP;
            }
        }
    }

    // Command sender, permissions and operator status, like CraftEntity.

    @SuppressWarnings("deprecation")
    private @Nullable Object senderMethods(Object proxy, String n, Object[] a) {
        Object arg = a.length > 0 ? a[0] : null;
        switch (n) {
            case "sendMessage", "sendRawMessage" -> {
                // Entities ignore messages, like Entity sendSystemMessage.
                return null;
            }
            case "getServer" -> {
                return Bukkit.getServer();
            }
            case "name" -> {
                return nameComponent(self(proxy));
            }
            case "spigot" -> {
                return new Entity.Spigot() {
                    @Override
                    public void sendMessage(net.md_5.bungee.api.chat.BaseComponent component) {
                        // Entities ignore messages.
                    }

                    @Override
                    public void sendMessage(net.md_5.bungee.api.chat.BaseComponent... components) {
                        // Entities ignore messages.
                    }

                    @Override
                    public void sendMessage(@Nullable UUID sender, net.md_5.bungee.api.chat.BaseComponent component) {
                        // Entities ignore messages.
                    }

                    @Override
                    public void sendMessage(@Nullable UUID sender,
                            net.md_5.bungee.api.chat.BaseComponent... components) {
                        // Entities ignore messages.
                    }
                };
            }
            case "isOp" -> {
                return Perms.BASE.isOp();
            }
            case "setOp" -> {
                Perms.BASE.setOp((Boolean) arg);
                return null;
            }
            case "isPermissionSet" -> {
                return arg instanceof Permission p ? Perms.BASE.isPermissionSet(p) : Perms.BASE.isPermissionSet((String) arg);
            }
            case "hasPermission" -> {
                return arg instanceof Permission p ? Perms.BASE.hasPermission(p) : Perms.BASE.hasPermission((String) arg);
            }
            case "addAttachment" -> {
                Plugin plugin = (Plugin) arg;
                if (a.length == 1) {
                    return Perms.BASE.addAttachment(plugin);
                }
                if (a.length == 2) {
                    return Perms.BASE.addAttachment(plugin, (Integer) a[1]);
                }
                if (a.length == 3) {
                    return Perms.BASE.addAttachment(plugin, (String) a[1], (Boolean) a[2]);
                }
                return Perms.BASE.addAttachment(plugin, (String) a[1], (Boolean) a[2], (Integer) a[3]);
            }
            case "removeAttachment" -> {
                Perms.BASE.removeAttachment((PermissionAttachment) arg);
                return null;
            }
            case "recalculatePermissions" -> {
                Perms.BASE.recalculatePermissions();
                return null;
            }
            case "getEffectivePermissions" -> {
                return Perms.BASE.getEffectivePermissions();
            }
            default -> {
                return SKIP;
            }
        }
    }
}
