package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.LiveStack;
import dev.magnetite.bridge.inventory.PotionLevels;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.StateBlockData;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ThreadLocalRandom;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.Keyed;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.AbstractArrow;
import org.bukkit.entity.AbstractWindCharge;
import org.bukkit.entity.Arrow;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EvokerFangs;
import org.bukkit.entity.ExperienceOrb;
import org.bukkit.entity.Explosive;
import org.bukkit.entity.FallingBlock;
import org.bukkit.entity.Fireball;
import org.bukkit.entity.Firework;
import org.bukkit.entity.FishHook;
import org.bukkit.entity.IceBall;
import org.bukkit.entity.Item;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.ShulkerBullet;
import org.bukkit.entity.SizedFireball;
import org.bukkit.entity.Snowball;
import org.bukkit.entity.SpectralArrow;
import org.bukkit.entity.TNTPrimed;
import org.bukkit.entity.ThrowableProjectile;
import org.bukkit.entity.ThrownPotion;
import org.bukkit.entity.Trident;
import org.bukkit.entity.WitherSkull;
import org.bukkit.entity.minecart.ExplosiveMinecart;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.FireworkMeta;
import org.bukkit.inventory.meta.PotionMeta;
import org.bukkit.potion.PotionData;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Methods of items, orbs and projectiles over HostCall.THING_STATE. */
final class ThingState {

    /** Returned when a method is not one of these. */
    static final Object SKIP = new Object();

    private static final int NONE = 0;
    private static final int LONG = 1;
    private static final int DOUBLE = 2;
    private static final int TEXT = 3;
    private static final int ITEM = 4;
    private static final int BYTES = 5;

    /** Answer of a write Rust refused. */
    static final Object REFUSED = new Object();

    private ThingState() {
    }

    private static Wire.Writer value(Wire.Writer w, @Nullable Object value) {
        if (value == null) {
            w.i32(NONE);
        } else if (value instanceof Boolean b) {
            w.i32(LONG).i64(b ? 1 : 0);
        } else if (value instanceof Double || value instanceof Float) {
            w.i32(DOUBLE).i64(Double.doubleToLongBits(((Number) value).doubleValue()));
        } else if (value instanceof Number n) {
            w.i32(LONG).i64(n.longValue());
        } else if (value instanceof ItemStack s) {
            w.i32(ITEM).bytes(ItemCodec.encode(s));
        } else if (value instanceof byte[] b) {
            w.i32(BYTES).bytes(b);
        } else {
            w.i32(TEXT).text(value.toString());
        }
        return w;
    }

    private static @Nullable Object decode(Wire.Reader in) {
        return switch (in.i32()) {
            case LONG -> in.i64();
            case DOUBLE -> Double.longBitsToDouble(in.i64());
            case TEXT -> in.text();
            case ITEM -> {
                ItemStack s = ItemCodec.decode(in.bytes());
                yield s == null ? ItemStack.empty() : s;
            }
            case BYTES -> in.bytes();
            default -> null;
        };
    }

    private static HostCall.Result call(int id, String key, boolean write, @Nullable Object value) {
        Wire.Writer w = new Wire.Writer().i32(id).text(key).i32(write ? 1 : 0);
        byte[] input = value(w, value).toBytes();
        return write ? Unspawned.ask(HostCall.THING_STATE, input) : Unspawned.read(HostCall.THING_STATE, input);
    }

    /** Reads one property. */
    static @Nullable Object get(int id, String key, @Nullable Object arg) {
        HostCall.Result r = call(id, key, false, arg);
        return r.ok() ? decode(r.reader()) : null;
    }

    static @Nullable Object get(int id, String key) {
        return get(id, key, null);
    }

    /** Reads a compound property. */
    static Map<String, Object> compound(int id, String key) {
        return get(id, key) instanceof byte[] b && b.length > 0 ? Nbt.decodeCompound(b) : Nbt.compound();
    }

    /** Writes one property and returns the answer. */
    static @Nullable Object set(int id, String key, @Nullable Object value) {
        HostCall.Result r = call(id, key, true, value);
        return r.ok() ? decode(r.reader()) : REFUSED;
    }

    // Writes a property for a void setter.
    static @Nullable Object put(int id, String key, @Nullable Object value) {
        set(id, key, value);
        return null;
    }

    static long num(int id, String key, long fallback) {
        return get(id, key) instanceof Number n ? n.longValue() : fallback;
    }

    static double real(int id, String key, double fallback) {
        return get(id, key) instanceof Number n ? n.doubleValue() : fallback;
    }

    static boolean flag(int id, String key) {
        return num(id, key, 0) != 0;
    }

    static String text(int id, String key) {
        return get(id, key) instanceof String s ? s : "";
    }

    static ItemStack item(int id, String key) {
        return get(id, key) instanceof ItemStack s ? s : ItemStack.empty();
    }

    static @Nullable UUID uuid(String s) {
        return s.isEmpty() ? null : UUID.fromString(s);
    }

    static @Nullable Entity entity(long id) {
        if (id < 0) {
            return null;
        }
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (p.getEntityId() == id) {
                return p;
            }
        }
        return MagnetiteMob.byId((int) id);
    }

    static int idOf(@Nullable Object e) {
        return e instanceof Entity en ? en.getEntityId() : -1;
    }

    static Vector vector(String s) {
        String[] p = s.split(",");
        if (p.length != 3) {
            return new Vector();
        }
        return new Vector(Double.parseDouble(p[0]), Double.parseDouble(p[1]), Double.parseDouble(p[2]));
    }

    static String text(Vector v) {
        return v.getX() + "," + v.getY() + "," + v.getZ();
    }

    static void check(boolean ok, String message) {
        if (!ok) {
            throw new IllegalArgumentException(message);
        }
    }

    // Numbers to the type the method returns.
    private static @Nullable Object cast(@Nullable Object v, Class<?> type) {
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
            if (type == byte.class || type == Byte.class) {
                return n.byteValue();
            }
            if (type == short.class || type == Short.class) {
                return n.shortValue();
            }
        }
        return v;
    }

    /** Answers a method of a non living entity. */
    static @Nullable Object invoke(int id, Object proxy, Method m, Object[] a) {
        if (id < 0) {
            return SKIP;
        }
        String n = m.getName();
        Object out = answer(id, proxy, n, a);
        if (out == SKIP) {
            out = ThingFixtures.answer(id, proxy, n, a);
        }
        return out == SKIP ? SKIP : cast(out, m.getReturnType());
    }

    private static @Nullable Object answer(int id, Object proxy, String n, Object[] a) {
        Object arg = a.length > 0 ? a[0] : null;
        if (proxy instanceof Item) {
            return item(id, n, arg);
        }
        if (proxy instanceof ExperienceOrb) {
            return orb(id, n, arg);
        }
        if (proxy instanceof AbstractArrow) {
            Object out = proxy instanceof Arrow ? tipped(id, n, arg, a) : SKIP;
            if (out == SKIP && proxy instanceof SpectralArrow) {
                out = spectral(id, n, arg);
            }
            if (out == SKIP && proxy instanceof Trident) {
                out = trident(id, n, arg);
            }
            if (out == SKIP) {
                out = arrow(id, proxy, n, arg, a);
            }
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof ThrownPotion) {
            Object out = potion(id, n, arg);
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof ThrowableProjectile && !(proxy instanceof AbstractArrow)) {
            if (n.equals("getItem")) {
                return item(id, "thrown_item");
            }
            if (n.equals("setItem")) {
                check(arg != null, "ItemStack cannot be null");
                return put(id, "thrown_item", arg);
            }
            if (n.equals("getWeapon") && (proxy instanceof Snowball || proxy instanceof IceBall)) {
                return item(id, "thrown_item");
            }
        }
        if (proxy instanceof Firework) {
            Object out = firework(id, n, arg);
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof Fireball) {
            Object out = fireball(id, proxy, n, arg);
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof ShulkerBullet) {
            Object out = bullet(id, n, arg);
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof FishHook) {
            Object out = hook(id, proxy, n, arg, a);
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof EvokerFangs) {
            switch (n) {
                case "getOwner" -> {
                    return entity(num(id, "owner_id", -1)) instanceof LivingEntity l ? l : null;
                }
                case "setOwner" -> {
                    return put(id, "owner", idOf(arg));
                }
                case "getAttackDelay" -> {
                    return num(id, "warmup", 0);
                }
                case "setAttackDelay" -> {
                    return put(id, "warmup", arg);
                }
                default -> {
                }
            }
        }
        if (proxy instanceof TNTPrimed) {
            switch (n) {
                case "getFuseTicks" -> {
                    return num(id, "fuse", 80);
                }
                case "setFuseTicks" -> {
                    return put(id, "fuse", arg);
                }
                case "getSource" -> {
                    return entity(num(id, "owner_id", -1));
                }
                case "setSource" -> {
                    return put(id, "owner", arg instanceof LivingEntity l ? l.getEntityId() : -1);
                }
                case "getBlockData" -> {
                    return StateBlockData.ofState((int) num(id, "tnt_block", 0));
                }
                case "setBlockData" -> {
                    check(arg != null, "BlockData cannot be null");
                    return put(id, "tnt_block", StateBlockData.stateOf((BlockData) arg));
                }
                default -> {
                }
            }
        }
        if (proxy instanceof Explosive && !(proxy instanceof ExplosiveMinecart)) {
            switch (n) {
                case "getYield" -> {
                    return (float) real(id, "power", 0);
                }
                case "setYield" -> {
                    return put(id, "power", ((Number) arg).doubleValue());
                }
                case "isIncendiary" -> {
                    return flag(id, "incendiary");
                }
                case "setIsIncendiary" -> {
                    return put(id, "incendiary", arg);
                }
                default -> {
                }
            }
        }
        if (proxy instanceof FallingBlock) {
            Object out = falling(id, n, arg);
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof Projectile) {
            return projectile(id, n, arg, a);
        }
        return SKIP;
    }

    private static @Nullable Object item(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "getItemStack" -> LiveStack.tie(item(id, "stack"), () -> item(id, "stack"), s -> put(id, "stack", s));
            case "setItemStack" -> {
                check(arg != null, "ItemStack cannot be null");
                yield put(id, "stack", arg);
            }
            case "getPickupDelay" -> num(id, "pickup_delay", 0);
            case "setPickupDelay" -> put(id, "pickup_delay", Math.min((Integer) arg, Short.MAX_VALUE));
            case "isUnlimitedLifetime" -> flag(id, "unlimited");
            case "setUnlimitedLifetime" -> put(id, "unlimited", arg);
            case "willAge" -> flag(id, "will_age");
            case "setWillAge" -> put(id, "will_age", arg);
            case "getOwner" -> uuid(text(id, "item_owner"));
            case "setOwner" -> put(id, "item_owner", arg == null ? "" : arg.toString());
            case "getThrower" -> uuid(text(id, "thrower"));
            case "setThrower" -> put(id, "thrower", arg == null ? "" : arg.toString());
            case "canMobPickup" -> flag(id, "mob_pickup");
            case "setCanMobPickup" -> put(id, "mob_pickup", arg);
            case "canPlayerPickup" -> flag(id, "player_pickup");
            case "setCanPlayerPickup" -> put(id, "player_pickup", arg);
            case "getHealth" -> num(id, "item_health", 5);
            case "setHealth" -> put(id, "item_health", ((Number) arg).intValue());
            default -> SKIP;
        };
    }

    private static @Nullable Object orb(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "getExperience" -> num(id, "xp", 0);
            case "setExperience" -> put(id, "xp", arg);
            case "getCount" -> num(id, "count", 1);
            case "setCount" -> {
                yield put(id, "count", arg);
            }
            case "getTriggerEntityId" -> uuid(text(id, "orb_trigger"));
            case "getSourceEntityId" -> uuid(text(id, "orb_source"));
            case "getSpawnReason" -> orbReason(text(id, "orb_reason"));
            default -> SKIP;
        };
    }

    private static ExperienceOrb.SpawnReason orbReason(String name) {
        for (ExperienceOrb.SpawnReason r : ExperienceOrb.SpawnReason.values()) {
            if (r.name().equals(name)) {
                return r;
            }
        }
        return ExperienceOrb.SpawnReason.UNKNOWN;
    }

    private static @Nullable Object projectile(int id, String n, @Nullable Object arg, Object[] a) {
        return switch (n) {
            case "doesBounce" -> false;
            case "setBounce" -> null;
            case "hasLeftShooter" -> flag(id, "left_owner");
            case "setHasLeftShooter" -> put(id, "left_owner", arg);
            case "hasBeenShot" -> flag(id, "shot");
            case "setHasBeenShot" -> put(id, "shot", arg);
            case "getOwnerUniqueId" -> uuid(text(id, "owner_uuid"));
            case "canHitEntity" -> {
                check(arg != null, "Entity cannot be null");
                yield get(id, "can_hit", idOf(arg)) instanceof Number b && b.longValue() != 0;
            }
            case "hitEntity" -> {
                check(arg != null, "Entity cannot be null");
                yield put(id, "hit", a.length > 1 ? hitAt(arg, (Vector) a[1]) : idOf(arg));
            }
            default -> SKIP;
        };
    }

    // An entity with the place where a projectile hits it.
    private static String hitAt(Object entity, Vector at) {
        return idOf(entity) + "," + at.getX() + "," + at.getY() + "," + at.getZ();
    }

    private static @Nullable Object arrow(int id, Object proxy, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getKnockbackStrength" -> {
                return 0;
            }
            case "setKnockbackStrength" -> {
                check((Integer) arg >= 0, "Knockback value (" + arg + ") cannot be negative");
                return null;
            }
            case "getDamage" -> {
                return real(id, "damage", 2.0);
            }
            case "setDamage" -> {
                check((Double) arg >= 0, "Damage value (" + arg + ") must be positive");
                return put(id, "damage", arg);
            }
            case "getPierceLevel" -> {
                return num(id, "pierce", 0);
            }
            case "setPierceLevel" -> {
                int level = (Integer) arg;
                check(level >= 0 && level <= 127, "Pierce level (" + level + ") out of range, expected 0 < level < 127");
                return put(id, "pierce", level);
            }
            case "isCritical" -> {
                return flag(id, "crit");
            }
            case "setCritical" -> {
                return put(id, "crit", arg);
            }
            case "isInBlock" -> {
                return flag(id, "in_ground");
            }
            case "getAttachedBlock" -> {
                List<Block> blocks = attached(id, proxy);
                return blocks.isEmpty() ? null : blocks.get(0);
            }
            case "getAttachedBlocks" -> {
                return attached(id, proxy);
            }
            case "getPickupStatus" -> {
                return AbstractArrow.PickupStatus.values()[(int) num(id, "pickup", 1)];
            }
            case "setPickupStatus" -> {
                check(arg != null, "PickupStatus cannot be null");
                return put(id, "pickup", ((AbstractArrow.PickupStatus) arg).ordinal());
            }
            case "isShotFromCrossbow" -> {
                return flag(id, "from_crossbow");
            }
            case "setShotFromCrossbow" -> {
                // A function of the firing weapon now.
                return null;
            }
            case "getItem", "getItemStack" -> {
                return item(id, "arrow_item");
            }
            case "setItem", "setItemStack" -> {
                check(arg != null, "ItemStack cannot be null");
                return put(id, "arrow_item", arg);
            }
            case "getWeapon" -> {
                ItemStack w = item(id, "weapon");
                return w.isEmpty() ? null : w;
            }
            case "setWeapon" -> {
                // A trident is its own weapon.
                return proxy instanceof Trident ? null : put(id, "weapon", arg);
            }
            case "getLifetimeTicks" -> {
                return num(id, "life", 0);
            }
            case "setLifetimeTicks" -> {
                return put(id, "life", arg);
            }
            case "getHitSound" -> {
                NamespacedKey k = NamespacedKey.fromString(text(id, "hit_sound"));
                return k == null ? null : Registry.SOUNDS.get(k);
            }
            case "setHitSound" -> {
                check(arg != null, "Sound cannot be null");
                return put(id, "hit_sound", ((Keyed) arg).getKey().toString());
            }
            case "setShooter" -> {
                if (a.length < 2) {
                    return SKIP;
                }
                set(id, "owner", idOf(arg));
                // A player owner may pick a disallowed arrow up again.
                if ((Boolean) a[1] && arg instanceof Player && num(id, "pickup", 1) == 0) {
                    set(id, "pickup", 1);
                }
                return null;
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static List<Block> attached(int id, Object proxy) {
        List<Block> out = new ArrayList<>();
        Object list = set(id, "attached_blocks", null);
        if (!(list instanceof String s) || s.isEmpty()) {
            return out;
        }
        World w = ((Entity) proxy).getWorld();
        for (String part : s.split(";")) {
            String[] p = part.split(",");
            out.add(w.getBlockAt(Integer.parseInt(p[0]), Integer.parseInt(p[1]), Integer.parseInt(p[2])));
        }
        return out;
    }

    // Tipped arrows keep their potion in the pickup item.
    @SuppressWarnings("removal")
    private static @Nullable Object tipped(int id, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getBasePotionType" -> {
                return potionType(text(id, "arrow_potion"));
            }
            case "setBasePotionType" -> {
                return put(id, "arrow_potion", arg == null ? "" : ((PotionType) arg).getKey().toString());
            }
            case "getBasePotionData" -> {
                PotionType t = potionType(text(id, "arrow_potion"));
                return t == null ? null : PotionLevels.data(t);
            }
            case "setBasePotionData" -> {
                return put(id, "arrow_potion", arg == null ? ""
                        : PotionLevels.type((PotionData) arg).getKey().toString());
            }
            case "getColor" -> {
                long c = num(id, "arrow_color", -1);
                return c == -1 ? null : Color.fromARGB((int) c);
            }
            case "setColor" -> {
                return put(id, "arrow_color", arg == null ? -1 : ((Color) arg).asARGB());
            }
            default -> {
                return customEffects(id, "arrow_effects", n, arg, a);
            }
        }
    }

    /** The custom effect methods shared by tipped arrows and clouds. */
    static @Nullable Object customEffects(int id, String key, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "hasCustomEffects" -> {
                return !effects(text(id, key)).isEmpty();
            }
            case "getCustomEffects" -> {
                return effects(text(id, key));
            }
            case "hasCustomEffect" -> {
                for (PotionEffect e : effects(text(id, key))) {
                    if (e.getType().equals(arg)) {
                        return true;
                    }
                }
                return false;
            }
            case "addCustomEffect" -> {
                PotionEffect effect = (PotionEffect) arg;
                check(effect != null, "PotionEffect cannot be null");
                List<PotionEffect> list = effects(text(id, key));
                boolean had = list.removeIf(e -> e.getType().equals(effect.getType()));
                if (had && !(Boolean) a[1]) {
                    return false;
                }
                list.add(effect);
                set(id, key, effectsText(list));
                return true;
            }
            case "removeCustomEffect" -> {
                List<PotionEffect> list = effects(text(id, key));
                boolean had = list.removeIf(e -> e.getType().equals(arg));
                if (had) {
                    set(id, key, effectsText(list));
                }
                return had;
            }
            case "clearCustomEffects" -> {
                return put(id, key, "");
            }
            default -> {
                return SKIP;
            }
        }
    }

    static @Nullable PotionType potionType(String key) {
        NamespacedKey k = NamespacedKey.fromString(key);
        return k == null || key.isEmpty() ? null : Registry.POTION.get(k);
    }

    /** Parses effect texts Rust sends. */
    static List<PotionEffect> effects(String s) {
        List<PotionEffect> out = new ArrayList<>();
        if (s.isEmpty()) {
            return out;
        }
        for (String part : s.split(";")) {
            String[] p = part.split(",");
            NamespacedKey k = NamespacedKey.fromString(p[0]);
            PotionEffectType type = k == null ? null : Registry.EFFECT.get(k);
            if (type == null || p.length != 6) {
                continue;
            }
            out.add(new PotionEffect(type, Integer.parseInt(p[2]), Integer.parseInt(p[1]), p[3].equals("1"),
                    p[4].equals("1"), p[5].equals("1")));
        }
        return out;
    }

    static String effectsText(Collection<PotionEffect> list) {
        StringBuilder b = new StringBuilder();
        for (PotionEffect e : list) {
            if (!b.isEmpty()) {
                b.append(';');
            }
            b.append(e.getType().getKey()).append(',').append(e.getAmplifier()).append(',')
                    .append(e.getDuration()).append(',').append(e.isAmbient() ? 1 : 0).append(',')
                    .append(e.hasParticles() ? 1 : 0).append(',').append(e.hasIcon() ? 1 : 0);
        }
        return b.toString();
    }

    private static @Nullable Object spectral(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "getGlowingTicks" -> num(id, "glow_ticks", 200);
            case "setGlowingTicks" -> {
                check((Integer) arg >= 0, "ticks must be >= 0");
                yield put(id, "glow_ticks", arg);
            }
            default -> SKIP;
        };
    }

    private static @Nullable Object trident(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "hasGlint" -> flag(id, "glint");
            case "setGlint" -> put(id, "glint", arg);
            case "getLoyaltyLevel" -> num(id, "loyalty", 0);
            case "setLoyaltyLevel" -> {
                int level = (Integer) arg;
                check(level >= 0 && level <= 127, "The loyalty level has to be between 0 and 127, was " + level);
                yield put(id, "loyalty", level);
            }
            case "hasDealtDamage" -> flag(id, "dealt");
            case "setHasDealtDamage" -> put(id, "dealt", arg);
            default -> SKIP;
        };
    }

    private static @Nullable Object potion(int id, String n, @Nullable Object arg) {
        switch (n) {
            case "getItem" -> {
                return item(id, "thrown_item");
            }
            case "setItem" -> {
                ItemStack s = (ItemStack) arg;
                check(s != null, "ItemStack cannot be null");
                check(s.getType() == Material.SPLASH_POTION || s.getType() == Material.LINGERING_POTION,
                        "ItemStack material must be Material.LINGERING_POTION or Material.SPLASH_POTION but was "
                                + s.getType());
                return put(id, "thrown_item", s);
            }
            case "getEffects" -> {
                return effects(text(id, "potion_effects"));
            }
            case "getPotionMeta" -> {
                return (PotionMeta) item(id, "thrown_item").getItemMeta();
            }
            case "setPotionMeta" -> {
                ItemStack s = item(id, "thrown_item");
                s.setItemMeta((PotionMeta) arg);
                return put(id, "thrown_item", s);
            }
            case "splash" -> {
                return put(id, "splash", null);
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static @Nullable Object firework(int id, String n, @Nullable Object arg) {
        switch (n) {
            case "getFireworkMeta" -> {
                return (FireworkMeta) item(id, "firework_item").getItemMeta();
            }
            case "setFireworkMeta" -> {
                FireworkMeta meta = (FireworkMeta) arg;
                check(meta != null, "FireworkMeta cannot be null");
                ItemStack s = item(id, "firework_item");
                s.setItemMeta(meta);
                set(id, "firework_item", s);
                // The flight time follows the new power.
                ThreadLocalRandom r = ThreadLocalRandom.current();
                return put(id, "lifetime", 10 * (1 + meta.getPower()) + r.nextInt(6) + r.nextInt(7));
            }
            case "getItem" -> {
                return item(id, "firework_item");
            }
            case "setItem" -> {
                ItemStack s = arg == null ? ItemStack.of(Material.FIREWORK_ROCKET) : (ItemStack) arg;
                return put(id, "firework_item", s);
            }
            case "setAttachedTo" -> {
                if (detonated(id)) {
                    return false;
                }
                set(id, "attached", idOf(arg));
                return true;
            }
            case "getAttachedTo" -> {
                return entity(num(id, "attached", -1)) instanceof LivingEntity l ? l : null;
            }
            case "setLife", "setTicksFlown" -> {
                int ticks = (Integer) arg;
                check(ticks >= 0, "ticks must not be negative");
                if (n.equals("setLife") && detonated(id)) {
                    return false;
                }
                set(id, "life", ticks);
                return n.equals("setLife") ? Boolean.TRUE : null;
            }
            case "setMaxLife", "setTicksToDetonate" -> {
                int ticks = (Integer) arg;
                check(ticks > 0 || !n.equals("setMaxLife"), "ticks must be greater than 0");
                if (n.equals("setMaxLife") && detonated(id)) {
                    return false;
                }
                set(id, "lifetime", ticks);
                return n.equals("setMaxLife") ? Boolean.TRUE : null;
            }
            case "getTicksFlown" -> {
                return num(id, "life", 0);
            }
            case "getTicksToDetonate" -> {
                return num(id, "lifetime", 0);
            }
            case "detonate" -> {
                // The rocket bursts on its next tick.
                return put(id, "lifetime", 0);
            }
            case "isDetonated" -> {
                return detonated(id);
            }
            case "isShotAtAngle" -> {
                return flag(id, "shot_at_angle");
            }
            case "setShotAtAngle" -> {
                return put(id, "shot_at_angle", arg);
            }
            case "getSpawningEntity" -> {
                return uuid(text(id, "owner_uuid"));
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static boolean detonated(int id) {
        return num(id, "life", 0) > num(id, "lifetime", 0);
    }

    private static @Nullable Object fireball(int id, Object proxy, String n, @Nullable Object arg) {
        switch (n) {
            case "getDirection", "getAcceleration", "getPower" -> {
                return vector(text(id, "acceleration"));
            }
            case "setDirection" -> {
                check(arg != null, "Vector direction cannot be null");
                return put(id, "direction", text((Vector) arg));
            }
            case "setAcceleration", "setPower" -> {
                check(arg != null, "Vector acceleration cannot be null");
                return put(id, "acceleration", text((Vector) arg));
            }
            case "explode" -> {
                if (proxy instanceof AbstractWindCharge) {
                    return put(id, "wind_explode", null);
                }
                return SKIP;
            }
            default -> {
            }
        }
        if (proxy instanceof SizedFireball) {
            if (n.equals("getDisplayItem")) {
                return item(id, "fireball_item");
            }
            if (n.equals("setDisplayItem")) {
                return put(id, "fireball_item", arg instanceof ItemStack s ? s.asOne() : ItemStack.of(Material.FIRE_CHARGE));
            }
        }
        if (proxy instanceof WitherSkull) {
            if (n.equals("isCharged")) {
                return flag(id, "charged");
            }
            if (n.equals("setCharged")) {
                return put(id, "charged", arg);
            }
        }
        return SKIP;
    }

    // Vanilla direction ids of block faces.
    private static final BlockFace[] FACES = {BlockFace.DOWN, BlockFace.UP, BlockFace.NORTH, BlockFace.SOUTH,
        BlockFace.WEST, BlockFace.EAST};

    /** The vanilla direction id of a block face. */
    static int faceId(@Nullable BlockFace face) {
        for (int i = 0; i < FACES.length; i++) {
            if (FACES[i] == face) {
                return i;
            }
        }
        return -1;
    }

    static @Nullable BlockFace face(long id) {
        return id >= 0 && id < FACES.length ? FACES[(int) id] : null;
    }

    private static @Nullable Object bullet(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "getTarget" -> entity(num(id, "bullet_target", -1));
            case "setTarget" -> put(id, "bullet_target", idOf(arg));
            case "getTargetDelta" -> vector(text(id, "target_delta"));
            case "setTargetDelta" -> {
                check(arg != null, "Vector cannot be null");
                yield put(id, "target_delta", text((Vector) arg));
            }
            case "getCurrentMovementDirection" -> face(num(id, "bullet_dir", -1));
            case "setCurrentMovementDirection" -> put(id, "bullet_dir", faceId((BlockFace) arg));
            case "getFlightSteps" -> num(id, "steps", 0);
            case "setFlightSteps" -> put(id, "steps", arg);
            default -> SKIP;
        };
    }

    private static @Nullable Object hook(int id, Object proxy, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getMinWaitTime" -> {
                return num(id, "min_wait", 100);
            }
            case "setMinWaitTime" -> {
                int v = (Integer) arg;
                check(v >= 0 && v <= num(id, "max_wait", 600), "The minimum wait time should be between 0 and the maximum wait time.");
                return put(id, "min_wait", v);
            }
            case "getMaxWaitTime" -> {
                return num(id, "max_wait", 600);
            }
            case "setMaxWaitTime" -> {
                int v = (Integer) arg;
                check(v >= 0 && v >= num(id, "min_wait", 100), "The maximum wait time should be higher than or equal to 0 and the minimum wait time.");
                return put(id, "max_wait", v);
            }
            case "setWaitTime" -> {
                if (a.length == 1) {
                    check((Integer) arg >= 0, "The wait time should be higher than or equal to 0.");
                    return put(id, "wait_time", arg);
                }
                int min = (Integer) a[0];
                int max = (Integer) a[1];
                check(min >= 0 && max >= 0 && min <= max, "The minimum/maximum wait time should be higher than or equal to 0 and the minimum wait time.");
                set(id, "min_wait", min);
                return put(id, "max_wait", max);
            }
            case "getWaitTime" -> {
                return num(id, "wait_time", 0);
            }
            case "getMinLureTime" -> {
                return num(id, "min_lure", 20);
            }
            case "setMinLureTime" -> {
                int v = (Integer) arg;
                check(v >= 0 && v <= num(id, "max_lure", 80), "The minimum lure time should be between 0 and the maximum wait time.");
                return put(id, "min_lure", v);
            }
            case "getMaxLureTime" -> {
                return num(id, "max_lure", 80);
            }
            case "setMaxLureTime" -> {
                int v = (Integer) arg;
                check(v >= 0 && v >= num(id, "min_lure", 20), "The maximum lure time should be higher than or equal to 0 and the minimum wait time.");
                return put(id, "max_lure", v);
            }
            case "setLureTime" -> {
                int min = (Integer) a[0];
                int max = (Integer) a[1];
                check(min >= 0 && max >= 0 && min <= max, "The minimum/maximum lure time should be higher than or equal to 0 and the minimum wait time.");
                set(id, "min_lure", min);
                return put(id, "max_lure", max);
            }
            case "getMinLureAngle" -> {
                return (float) real(id, "min_angle", 0);
            }
            case "setMinLureAngle" -> {
                float v = (Float) arg;
                check(v <= real(id, "max_angle", 360), "The minimum lure angle should be less than the maximum lure angle.");
                return put(id, "min_angle", v);
            }
            case "getMaxLureAngle" -> {
                return (float) real(id, "max_angle", 360);
            }
            case "setMaxLureAngle" -> {
                float v = (Float) arg;
                check(v >= real(id, "min_angle", 0), "The minimum lure angle should be less than the maximum lure angle.");
                return put(id, "max_angle", v);
            }
            case "setLureAngle" -> {
                float min = (Float) a[0];
                float max = (Float) a[1];
                check(min <= max, "The minimum lure angle should be less than the maximum lure angle.");
                set(id, "min_angle", min);
                return put(id, "max_angle", max);
            }
            case "getMaxFishHookDistance" -> {
                return (float) real(id, "max_distance", 32);
            }
            case "setMaxFishHookDistance" -> {
                float v = (Float) arg;
                check(v > 0, "The maximum fish hook distance must be positive.");
                return put(id, "max_distance", v);
            }
            case "getApplyLure" -> {
                return flag(id, "apply_lure");
            }
            case "setApplyLure" -> {
                return put(id, "apply_lure", arg);
            }
            case "getBiteChance" -> {
                double chance = real(id, "bite_chance", -1);
                if (chance != -1) {
                    return chance;
                }
                // The weather default.
                Location at = ((Entity) proxy).getLocation();
                boolean rain = at.getWorld() != null && at.getWorld().hasStorm()
                        && at.getWorld().getHighestBlockYAt(at) <= at.getBlockY();
                return rain ? 1 / 300.0 : 1 / 500.0;
            }
            case "setBiteChance" -> {
                double v = (Double) arg;
                check(v >= 0 && v <= 1, "The bite chance must be between 0 and 1.");
                return put(id, "bite_chance", v);
            }
            case "isInOpenWater" -> {
                return flag(id, "open_water");
            }
            case "getHookedEntity" -> {
                return entity(num(id, "hooked", -1));
            }
            case "setHookedEntity" -> {
                return put(id, "hooked", idOf(arg));
            }
            case "pullHookedEntity" -> {
                return set(id, "pull", null) instanceof Number b && b.longValue() != 0;
            }
            case "isSkyInfluenced" -> {
                return flag(id, "sky");
            }
            case "setSkyInfluenced" -> {
                return put(id, "sky", arg);
            }
            case "isRainInfluenced" -> {
                return flag(id, "rain");
            }
            case "setRainInfluenced" -> {
                return put(id, "rain", arg);
            }
            case "getState" -> {
                return FishHook.HookState.values()[(int) num(id, "hook_state", 0)];
            }
            case "getTimeUntilBite" -> {
                return num(id, "bite_time", 0);
            }
            case "setTimeUntilBite" -> {
                check((Integer) arg >= 1, "The bite time must be at least 1 tick.");
                return put(id, "bite_time", arg);
            }
            case "resetFishingState" -> {
                return put(id, "reset", null);
            }
            case "retrieve" -> {
                EquipmentSlot slot = (EquipmentSlot) arg;
                check(slot == EquipmentSlot.HAND || slot == EquipmentSlot.OFF_HAND,
                        "Equipment slot must be HAND or OFF_HAND");
                Object wear = set(id, "retrieve", slot == EquipmentSlot.HAND ? 0 : 1);
                if (!(wear instanceof Number w)) {
                    throw new IllegalStateException("Unowned fishing hook or no fishing rod in the hand");
                }
                return w.intValue();
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static @Nullable Object falling(int id, String n, @Nullable Object arg) {
        switch (n) {
            case "getMaterial" -> {
                BlockData d = StateBlockData.ofState((int) num(id, "block_state", 0));
                return d == null ? Material.AIR : d.getMaterial();
            }
            case "getBlockData" -> {
                return StateBlockData.ofState((int) num(id, "block_state", 0));
            }
            case "setBlockData" -> {
                check(arg != null, "BlockData cannot be null");
                return put(id, "block_state", StateBlockData.stateOf((BlockData) arg));
            }
            case "getBlockState" -> {
                BlockData d = StateBlockData.ofState((int) num(id, "block_state", 0));
                return d == null ? null : d.createBlockState();
            }
            case "setBlockState" -> {
                check(arg != null, "BlockState cannot be null");
                return put(id, "block_state", StateBlockData.stateOf(((BlockState) arg).getBlockData()));
            }
            case "getDropItem" -> {
                return flag(id, "drop_item");
            }
            case "setDropItem" -> {
                return put(id, "drop_item", arg);
            }
            case "getCancelDrop" -> {
                return flag(id, "cancel_drop");
            }
            case "setCancelDrop" -> {
                return put(id, "cancel_drop", arg);
            }
            case "canHurtEntities" -> {
                return flag(id, "hurt_entities");
            }
            case "setHurtEntities" -> {
                return put(id, "hurt_entities", arg);
            }
            case "getDamagePerBlock" -> {
                return (float) real(id, "damage_per_block", 0);
            }
            case "setDamagePerBlock" -> {
                check((Float) arg >= 0, "damage must be >= 0.0, given " + arg);
                return put(id, "damage_per_block", arg);
            }
            case "getMaxDamage" -> {
                return num(id, "max_damage", 40);
            }
            case "setMaxDamage" -> {
                check((Integer) arg >= 0, "damage must be >= 0, given " + arg);
                return put(id, "max_damage", arg);
            }
            case "doesAutoExpire" -> {
                return flag(id, "auto_expire");
            }
            case "shouldAutoExpire" -> {
                return put(id, "auto_expire", arg);
            }
            default -> {
                return SKIP;
            }
        }
    }

    /** A text component from JSON Rust sent. */
    static Component component(String json) {
        return json.isEmpty() ? Component.empty() : Text.fromJson(json);
    }
}
