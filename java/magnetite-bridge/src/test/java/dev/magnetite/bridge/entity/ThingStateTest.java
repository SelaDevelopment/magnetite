package dev.magnetite.bridge.entity;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.NativeTable;
import dev.magnetite.bridge.Wire;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.lang.reflect.UndeclaredThrowableException;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.Rotation;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.AbstractArrow;
import org.bukkit.entity.AreaEffectCloud;
import org.bukkit.entity.Cushion;
import org.bukkit.entity.Arrow;
import org.bukkit.entity.Display;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.ExperienceOrb;
import org.bukkit.entity.Fireball;
import org.bukkit.entity.Firework;
import org.bukkit.entity.FishHook;
import org.bukkit.entity.Item;
import org.bukkit.entity.ItemFrame;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Minecart;
import org.bukkit.entity.ShulkerBullet;
import org.bukkit.entity.TNTPrimed;
import org.bukkit.entity.TextDisplay;
import org.bukkit.entity.minecart.HopperMinecart;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.Transformation;
import org.bukkit.util.Vector;
import org.joml.Quaternionf;
import org.joml.Vector3f;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

/** Calls every method of the non living entity types and round trips values through a fake host. */
@SuppressWarnings("restricted")
class ThingStateTest {

    private static final String NL = System.lineSeparator();
    /** Properties the fake host keeps, by entity id and key. */
    static final Map<String, Object> STATE = new ConcurrentHashMap<>();

    private static Object previous;
    private static Field current;

    @BeforeAll
    static void install() throws Exception {
        current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        previous = current.get(null);
        MethodHandle host = MethodHandles.lookup().findStatic(ThingStateTest.class, "host",
                MethodType.methodType(int.class, int.class, int.class, MemorySegment.class, int.class,
                        MemorySegment.class, int.class));
        MethodHandle[] downcalls = new MethodHandle[NativeTable.Slot.values().length];
        downcalls[NativeTable.Slot.HOST_CALL.index()] = host;
        Constructor<?> make = null;
        for (Constructor<?> c : NativeTable.class.getDeclaredConstructors()) {
            if (c.getParameterCount() == 4) {
                make = c;
            }
        }
        make.setAccessible(true);
        current.set(null, make.newInstance(MemorySegment.NULL, 5, downcalls, null));
    }

    @AfterAll
    static void restore() throws Exception {
        current.set(null, previous);
    }

    private static int answer(byte[] bytes, MemorySegment out, int capacity) {
        if (bytes.length <= capacity) {
            MemorySegment.copy(bytes, 0, out.reinterpret(capacity), JAVA_BYTE, 0, bytes.length);
        }
        return bytes.length;
    }

    // The fake host, it keeps numbers and texts and answers writes with nothing.
    static int host(int op, int world, MemorySegment in, int length, MemorySegment out, int capacity) {
        if (op != HostCall.THING_STATE) {
            return -1;
        }
        Wire.Reader r = new Wire.Reader(in.reinterpret(Math.max(length, 1)).asSlice(0, length).toArray(JAVA_BYTE));
        int id = r.i32();
        String key = id + "/" + r.text();
        boolean write = r.i32() != 0;
        Object value = switch (r.i32()) {
            case 1 -> r.i64();
            case 2 -> Double.longBitsToDouble(r.i64());
            case 3 -> r.text();
            default -> null;
        };
        if (write) {
            if (value == null) {
                STATE.remove(key);
            } else {
                STATE.put(key, value);
            }
            return answer(new Wire.Writer().i32(0).toBytes(), out, capacity);
        }
        Object v = STATE.get(key);
        if (v == null) {
            return -1;
        }
        Wire.Writer w = new Wire.Writer();
        if (v instanceof Long l) {
            w.i32(1).i64(l);
        } else if (v instanceof Double d) {
            w.i32(2).i64(Double.doubleToLongBits(d));
        } else {
            w.i32(3).text((String) v);
        }
        return answer(w.toBytes(), out, capacity);
    }

    private static int nextId = 7000;

    static Entity thing(EntityType type) throws Exception {
        int id = nextId++;
        Class<?> recType = Class.forName(MagnetiteMob.class.getName() + "$Rec");
        Constructor<?> rc = recType.getDeclaredConstructors()[0];
        rc.setAccessible(true);
        // Alive and not living, so the thing methods answer first.
        Object rec = rc.newInstance(id, type.getKey().toString(), new UUID(0, id), 0, new double[3], new double[3],
                0f, 0f, 0.0, 0.0, 1, -1, 0, 0, "", new ArrayList<>());
        Class<?> unsafeType = Class.forName("sun.misc.Unsafe");
        Field unsafeField = unsafeType.getDeclaredField("theUnsafe");
        unsafeField.setAccessible(true);
        MagnetiteMob handler = (MagnetiteMob) unsafeType.getMethod("allocateInstance", Class.class)
                .invoke(unsafeField.get(null), MagnetiteMob.class);
        set(handler, "id", id);
        set(handler, "type", type);
        set(handler, "rec", rec);
        set(handler, "snapshot", true);
        return (Entity) Proxy.newProxyInstance(Entity.class.getClassLoader(),
                new Class<?>[] {type.getEntityClass()}, handler);
    }

    @SuppressWarnings("unchecked")
    static <T> T thing(Class<T> type) throws Exception {
        for (EntityType t : EntityType.values()) {
            if (t.getEntityClass() == type) {
                return (T) thing(t);
            }
        }
        throw new IllegalArgumentException(type.getName());
    }

    private static void set(Object o, String name, Object v) throws Exception {
        Field f = MagnetiteMob.class.getDeclaredField(name);
        f.setAccessible(true);
        f.set(o, v);
    }

    private static String sig(Method m) {
        StringBuilder b = new StringBuilder(m.getName()).append('(');
        Class<?>[] p = m.getParameterTypes();
        for (int i = 0; i < p.length; i++) {
            b.append(i > 0 ? "," : "").append(p[i].getSimpleName());
        }
        return b.append(')').toString();
    }

    private static Object zero(Class<?> c) {
        if (c == boolean.class) {
            return false;
        }
        if (c == int.class) {
            return 0;
        }
        if (c == long.class) {
            return 0L;
        }
        if (c == double.class) {
            return 0.0;
        }
        if (c == float.class) {
            return 0f;
        }
        if (c == short.class) {
            return (short) 0;
        }
        if (c == byte.class) {
            return (byte) 0;
        }
        return null;
    }

    // True when the thing methods passed a call on, so it reached the generic entity code.
    private static boolean passedOn(Object proxy, Method m) throws Exception {
        Object[] args = new Object[m.getParameterCount()];
        for (int i = 0; i < args.length; i++) {
            args[i] = zero(m.getParameterTypes()[i]);
        }
        Method invoke = ThingState.class.getDeclaredMethod("invoke", int.class, Object.class, Method.class,
                Object[].class);
        invoke.setAccessible(true);
        try {
            return invoke.invoke(null, ((Entity) proxy).getEntityId(), proxy, m, args) == ThingState.SKIP;
        } catch (InvocationTargetException e) {
            Throwable t = e.getCause();
            while (t instanceof UndeclaredThrowableException || t instanceof InvocationTargetException) {
                t = t.getCause();
            }
            return t instanceof UnsupportedOperationException u && u.getMessage() != null
                    && u.getMessage().startsWith("Magnetite does not implement");
        }
    }

    // Interfaces whose methods the common entity code answers.
    private static final Set<String> COMMON = Set.of("Entity", "Metadatable", "CommandSender", "Permissible",
            "ServerOperator", "Nameable", "PersistentDataHolder", "PersistentDataViewHolder", "Audience",
            "HoverEventSource", "Identified", "Pointered", "DataComponentView", "Frictional", "Leashable",
            "Vehicle", "Object", "ForwardingAudience", "Emitter");

    @Test
    void everyThingMethodGetsAnAnswer() throws Exception {
        Map<String, Set<String>> gaps = new TreeMap<>();
        int called = 0;
        for (EntityType type : EntityType.values()) {
            Class<? extends Entity> k = type.getEntityClass();
            if (k == null || LivingEntity.class.isAssignableFrom(k) || type == EntityType.UNKNOWN
                    || type == EntityType.PLAYER) {
                continue;
            }
            Entity proxy = thing(type);
            for (Method m : k.getMethods()) {
                String owner = m.getDeclaringClass().getSimpleName();
                if (Modifier.isStatic(m.getModifiers()) || m.isDefault() || COMMON.contains(owner)) {
                    continue;
                }
                // The shooter of a projectile is the species code.
                if (m.getName().equals("getShooter") || m.getName().equals("setShooter") && m.getParameterCount() == 1) {
                    continue;
                }
                called++;
                if (passedOn(proxy, m)) {
                    gaps.computeIfAbsent(owner, x -> new TreeSet<>()).add(sig(m));
                }
            }
        }
        StringBuilder report = new StringBuilder("thing methods called " + called + NL);
        gaps.forEach((k, v) -> report.append("  ").append(k).append(' ').append(v).append(NL));
        System.out.println(report);
        assertTrue(called > 400, "too few thing methods called");
        assertTrue(gaps.isEmpty(), "unanswered thing methods " + gaps);
    }

    private static Object state(Entity e, String key) {
        return STATE.get(e.getEntityId() + "/" + key);
    }

    @Test
    @SuppressWarnings({"deprecation", "removal"})
    void itemsOrbsAndArrowsKeepTheirValues() throws Exception {
        Item item = thing(Item.class);
        item.setPickupDelay(40_000);
        assertEquals((long) Short.MAX_VALUE, state(item, "pickup_delay"), "clamped like Paper");
        item.setOwner(new UUID(3, 4));
        assertEquals(new UUID(3, 4), item.getOwner());
        item.setOwner(null);
        assertNull(item.getOwner());
        item.setWillAge(false);
        assertEquals(0L, state(item, "will_age"));
        ExperienceOrb orb = thing(ExperienceOrb.class);
        assertThrows(IllegalArgumentException.class, () -> orb.setCount(0));
        orb.setExperience(7);
        assertEquals(7, orb.getExperience());
        assertEquals(ExperienceOrb.SpawnReason.UNKNOWN, orb.getSpawnReason());
        Arrow arrow = thing(Arrow.class);
        arrow.setDamage(4.5);
        assertEquals(4.5, arrow.getDamage());
        assertThrows(IllegalArgumentException.class, () -> arrow.setDamage(-1));
        assertThrows(IllegalArgumentException.class, () -> arrow.setPierceLevel(128));
        arrow.setPickupStatus(AbstractArrow.PickupStatus.CREATIVE_ONLY);
        assertEquals(2L, state(arrow, "pickup"));
        assertEquals(AbstractArrow.PickupStatus.CREATIVE_ONLY, arrow.getPickupStatus());
        assertEquals(0, arrow.getKnockbackStrength(), "a function of the weapon now");
        assertFalse(arrow.doesBounce());
        arrow.setColor(Color.fromARGB(0xff112233));
        assertEquals((long) 0xff112233, state(arrow, "arrow_color"));
        // The three argument PotionEffect is ambient, like Bukkit.
        assertTrue(arrow.addCustomEffect(new PotionEffect(PotionEffectType.SPEED, 100, 1), false));
        assertFalse(arrow.addCustomEffect(new PotionEffect(PotionEffectType.SPEED, 200, 0), false));
        assertEquals("minecraft:speed,1,100,1,1,1", state(arrow, "arrow_effects"));
        assertTrue(arrow.hasCustomEffect(PotionEffectType.SPEED));
        assertTrue(arrow.removeCustomEffect(PotionEffectType.SPEED));
        assertFalse(arrow.hasCustomEffects());
    }

    @Test
    @SuppressWarnings({"deprecation", "removal"})
    void projectilesAndVehiclesKeepTheirRules() throws Exception {
        // Fireball is the shared interface, so the test uses the large fireball type.
        Fireball ball = (Fireball) thing(EntityType.FIREBALL);
        ball.setDirection(new Vector(0, 0, 2));
        assertEquals("0.0,0.0,2.0", state(ball, "direction"));
        STATE.put(ball.getEntityId() + "/acceleration", "0.0,0.1,0.0");
        assertEquals(new Vector(0, 0.1, 0), ball.getAcceleration());
        Firework rocket = thing(Firework.class);
        STATE.put(rocket.getEntityId() + "/life", 3L);
        STATE.put(rocket.getEntityId() + "/lifetime", 20L);
        assertFalse(rocket.isDetonated());
        rocket.detonate();
        assertTrue(rocket.isDetonated(), "the burst comes on the next tick");
        assertFalse(rocket.setLife(5), "a burst rocket keeps its life");
        TNTPrimed tnt = thing(TNTPrimed.class);
        tnt.setYield(6f);
        assertEquals(6.0, state(tnt, "power"));
        tnt.setIsIncendiary(true);
        assertTrue(tnt.isIncendiary());
        ShulkerBullet bullet = thing(ShulkerBullet.class);
        bullet.setCurrentMovementDirection(BlockFace.WEST);
        assertEquals(4L, state(bullet, "bullet_dir"));
        assertEquals(BlockFace.WEST, bullet.getCurrentMovementDirection());
        FishHook hook = thing(FishHook.class);
        hook.setWaitTime(50, 70);
        assertEquals(50, hook.getMinWaitTime());
        assertThrows(IllegalArgumentException.class, () -> hook.setMinWaitTime(90));
        assertThrows(IllegalArgumentException.class, () -> hook.setBiteChance(2));
        Minecart cart = (Minecart) thing(EntityType.MINECART);
        cart.setMaxSpeed(-1);
        assertNull(state(cart, "max_speed"), "a negative speed is ignored");
        cart.setDerailedVelocityMod(new Vector(0.25, 0.5, 0.25));
        assertEquals("0.25,0.5,0.25", state(cart, "derailed"));
        // Boats take leads, an untied boat has nothing to drop.
        org.bukkit.entity.Boat boat = (org.bukkit.entity.Boat) thing(EntityType.OAK_BOAT);
        assertFalse(boat.setLeashHolder(null));
        HopperMinecart hopper = thing(HopperMinecart.class);
        assertThrows(UnsupportedOperationException.class, hopper::getPickupCooldown);
        AreaEffectCloud cloud = thing(AreaEffectCloud.class);
        cloud.setColor(Color.fromRGB(0x123456));
        assertEquals((long) (0x123456 | 0xff000000), state(cloud, "color"));
        assertEquals(Color.fromRGB(0x123456), cloud.getColor());
    }

    @Test
    void framesAndDisplaysKeepTheirValues() throws Exception {
        ItemFrame frame = thing(ItemFrame.class);
        frame.setRotation(Rotation.FLIPPED_45);
        assertEquals(5L, state(frame, "frame_rotation"));
        assertEquals(Rotation.FLIPPED_45, frame.getRotation());
        assertThrows(IllegalArgumentException.class, () -> frame.setItemDropChance(2f));
        STATE.put(frame.getEntityId() + "/facing", 2L);
        assertEquals(BlockFace.NORTH, frame.getFacing());
        assertEquals(BlockFace.SOUTH, frame.getAttachedFace());
        TextDisplay text = thing(TextDisplay.class);
        text.setShadowed(true);
        text.setAlignment(TextDisplay.TextAlignment.RIGHT);
        assertEquals(17L, state(text, "text_flags"));
        assertEquals(TextDisplay.TextAlignment.RIGHT, text.getAlignment());
        text.setBackgroundColor(null);
        assertEquals(-1L, state(text, "background"));
        assertNull(text.getBackgroundColor());
        text.setBrightness(new Display.Brightness(7, 12));
        assertEquals((long) (7 << 4 | 12 << 20), state(text, "brightness"));
        assertEquals(new Display.Brightness(7, 12), text.getBrightness());
        Transformation t = new Transformation(new Vector3f(1, 2, 3), new Quaternionf(), new Vector3f(2, 2, 2),
                new Quaternionf());
        text.setTransformation(t);
        assertEquals(t, text.getTransformation());
        assertThrows(IllegalArgumentException.class, () -> text.setTeleportDuration(60));
        Cushion cushion = thing(Cushion.class);
        assertEquals(DyeColor.WHITE, cushion.getColor());
        cushion.setColor(DyeColor.LIME);
        assertEquals(5L, state(cushion, "cushion_color"), "the vanilla dye id");
        assertEquals(DyeColor.LIME, cushion.getColor());
        assertThrows(IllegalArgumentException.class, () -> cushion.setColor(null));
        List<String> keys = new ArrayList<>(STATE.keySet());
        assertFalse(keys.isEmpty());
    }
}
