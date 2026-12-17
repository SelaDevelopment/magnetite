package dev.magnetite.bridge.entity;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.SkinParts;
import com.destroystokyo.paper.entity.villager.Reputation;
import com.destroystokyo.paper.entity.villager.ReputationType;
import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.NativeTable;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Array;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.lang.reflect.UndeclaredThrowableException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.util.TriState;
import org.bukkit.DyeColor;
import org.bukkit.block.BlockFace;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.boss.BossBar;
import org.bukkit.entity.ArmorStand;
import org.bukkit.entity.Bee;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Fox;
import org.bukkit.entity.Frostbite;
import org.bukkit.entity.Horse;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Llama;
import org.bukkit.entity.Mannequin;
import org.bukkit.entity.Mob;
import org.bukkit.entity.Panda;
import org.bukkit.entity.Pose;
import org.bukkit.entity.Rabbit;
import org.bukkit.entity.Shulker;
import org.bukkit.entity.TropicalFish;
import org.bukkit.entity.Villager;
import org.bukkit.entity.Wither;
import org.bukkit.entity.Zombie;
import org.bukkit.entity.ZombieVillager;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.MainHand;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

/** Calls every species method on a mob proxy and counts those that still throw. */
@SuppressWarnings("restricted")
class MobSpeciesTest {

    private static final int MOB_STATE = HostCall.MOB_STATE;
    private static final String NL = System.lineSeparator();

    /** Properties the fake host keeps. */
    static final Map<String, Object> STATE = new ConcurrentHashMap<>();

    private static Object previous;
    private static Field current;

    @BeforeAll
    static void install() throws Exception {
        current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        previous = current.get(null);
        MethodHandle host = MethodHandles.lookup().findStatic(MobSpeciesTest.class, "host",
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

    // The fake host call.
    static int host(int op, int world, MemorySegment in, int length, MemorySegment out, int capacity) {
        if (op != MOB_STATE) {
            return -1;
        }
        Wire.Reader r = new Wire.Reader(in.reinterpret(Math.max(length, 1)).asSlice(0, length).toArray(JAVA_BYTE));
        int id = r.i32();
        String key = id + "/" + r.text();
        if (r.i32() == 0) {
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
            byte[] bytes = w.toBytes();
            if (bytes.length <= capacity) {
                MemorySegment.copy(bytes, 0, out.reinterpret(capacity), JAVA_BYTE, 0, bytes.length);
            }
            return bytes.length;
        }
        switch (r.i32()) {
            case 1 -> STATE.put(key, r.i64());
            case 2 -> STATE.put(key, Double.longBitsToDouble(r.i64()));
            case 3 -> STATE.put(key, r.text());
            default -> STATE.remove(key);
        }
        return 0;
    }

    /** Makes a live looking mob proxy without touching the native table. */
    static Entity mob(EntityType type, int id) throws Exception {
        Class<?> recType = Class.forName(MagnetiteMob.class.getName() + "$Rec");
        Constructor<?> rc = recType.getDeclaredConstructors()[0];
        rc.setAccessible(true);
        Object rec = rc.newInstance(id, type.getKey().toString(), new UUID(0, id), 0, new double[3], new double[3],
                0f, 0f, 20.0, 20.0, 1 | 32, -1, 0, 0, "", new ArrayList<>());
        // The constructor reads the tick through the native table.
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
        if (c.isArray()) {
            return Array.newInstance(c.getComponentType(), 0);
        }
        return null;
    }

    // True when a call reached the not implemented error.
    private static boolean missing(Object proxy, Method m) {
        Object[] args = new Object[m.getParameterCount()];
        for (int i = 0; i < args.length; i++) {
            args[i] = zero(m.getParameterTypes()[i]);
        }
        try {
            m.invoke(proxy, args);
            return false;
        } catch (InvocationTargetException e) {
            Throwable t = e.getCause();
            while (t instanceof UndeclaredThrowableException || t instanceof InvocationTargetException) {
                t = t.getCause();
            }
            return t instanceof UnsupportedOperationException u && u.getMessage() != null
                    && u.getMessage().startsWith("Magnetite does not implement");
        } catch (ReflectiveOperationException e) {
            return false;
        }
    }

    /** Calls the species methods of every living type. */
    static Map<String, Map<String, Boolean>> coverage() throws Exception {
        Set<String> common = new HashSet<>();
        for (Class<?> c : new Class<?>[] {LivingEntity.class, Mob.class}) {
            for (Method m : c.getMethods()) {
                common.add(sig(m));
            }
        }
        Map<String, Map<String, Boolean>> out = new TreeMap<>();
        int id = 4000;
        for (EntityType type : EntityType.values()) {
            Class<? extends Entity> k = type.getEntityClass();
            if (k == null || !LivingEntity.class.isAssignableFrom(k) || HumanEntity.class.isAssignableFrom(k)) {
                continue;
            }
            Entity proxy = mob(type, id++);
            for (Method m : k.getMethods()) {
                if (Modifier.isStatic(m.getModifiers()) || common.contains(sig(m))) {
                    continue;
                }
                boolean gap = missing(proxy, m);
                out.computeIfAbsent(m.getDeclaringClass().getSimpleName(), x -> new TreeMap<>())
                        .merge(sig(m), gap, Boolean::logicalOr);
            }
        }
        return out;
    }

    @Test
    void speciesCoverage() throws Exception {
        Map<String, Map<String, Boolean>> counts = coverage();
        int total = 0;
        int missing = 0;
        StringBuilder report = new StringBuilder("species coverage, missing of called per interface" + NL);
        StringBuilder gaps = new StringBuilder();
        for (Map.Entry<String, Map<String, Boolean>> e : counts.entrySet()) {
            int n = 0;
            for (Map.Entry<String, Boolean> m : e.getValue().entrySet()) {
                if (m.getValue()) {
                    n++;
                    gaps.append(e.getKey()).append('.').append(m.getKey()).append(NL);
                }
            }
            total += e.getValue().size();
            missing += n;
            report.append("  ").append(e.getKey()).append(' ').append(n).append(" of ").append(e.getValue().size())
                    .append(NL);
        }
        report.append("  total ").append(missing).append(" of ").append(total).append(NL);
        System.out.println(report);
        Files.writeString(Path.of("build", "species-gaps.txt"), gaps.toString());
        assertTrue(total > 0);
        // The most used species have every method.
        for (String done : List.of("Villager", "Merchant", "Zombie", "ZombieVillager", "Husk", "PigZombie",
                "AbstractHorse", "Horse", "ChestedHorse", "Llama", "SkeletonHorse", "Camel", "ArmorStand", "Wolf",
                "Cat", "Sheep", "Creeper", "Enderman", "Bee", "Fox", "Piglin", "PiglinAbstract", "Hoglin",
                "AbstractCubeMob", "Raider", "Spellcaster", "Evoker", "Vindicator", "Ravager", "Witch", "Ageable",
                "Breedable", "Animals", "Tameable", "Sittable", "Steerable", "Shearable", "Bucketable", "Panda",
                "Rabbit", "Parrot", "Axolotl", "Frog", "Goat", "Turtle", "Dolphin", "TropicalFish", "Shulker",
                "Phantom", "Vex", "Wither", "Skeleton", "AbstractSkeleton", "WanderingTrader", "Mannequin", "Boss")) {
            Map<String, Boolean> m = counts.get(done);
            if (m != null) {
                assertTrue(m.values().stream().noneMatch(b -> b), done + " has gaps " + m);
            }
        }
    }

    private static int stateId = 9000;

    @SuppressWarnings("unchecked")
    private static <T> T fresh(Class<T> type) throws Exception {
        for (EntityType t : EntityType.values()) {
            if (t.getEntityClass() == type) {
                return (T) mob(t, stateId++);
            }
        }
        throw new IllegalArgumentException(type.getName());
    }

    @Test
    @SuppressWarnings({"deprecation", "removal"})
    void enumsAndFlagsRoundTripThroughTheHost() throws Exception {
        Fox fox = fresh(Fox.class);
        fox.setFoxType(Fox.Type.SNOW);
        assertEquals("snow", STATE.get(fox.getEntityId() + "/variant"));
        assertEquals(Fox.Type.SNOW, fox.getFoxType());
        fox.setCrouching(true);
        assertTrue(fox.isCrouching());
        Panda panda = fresh(Panda.class);
        panda.setMainGene(Panda.Gene.WEAK);
        panda.setHiddenGene(Panda.Gene.LAZY);
        assertEquals(Panda.Gene.NORMAL, panda.getCombinedGene(), "a lone recessive gene hides");
        panda.setHiddenGene(Panda.Gene.WEAK);
        assertEquals(Panda.Gene.WEAK, panda.getCombinedGene());
        TropicalFish fish = fresh(TropicalFish.class);
        fish.setPattern(TropicalFish.Pattern.BETTY);
        fish.setBodyColor(DyeColor.ORANGE);
        fish.setPatternColor(DyeColor.GRAY);
        // Betty is large pattern four, orange is one and gray seven.
        assertEquals(1L + 4L * 256 + 65536L + 7L * 16777216, STATE.get(fish.getEntityId() + "/variant"));
        assertEquals(TropicalFish.Pattern.BETTY, fish.getPattern());
        assertEquals(DyeColor.GRAY, fish.getPatternColor());
        Rabbit rabbit = fresh(Rabbit.class);
        rabbit.setRabbitType(Rabbit.Type.THE_KILLER_BUNNY);
        assertEquals(99L, STATE.get(rabbit.getEntityId() + "/variant"));
        assertEquals(Rabbit.Type.THE_KILLER_BUNNY, rabbit.getRabbitType());
        Shulker shulker = fresh(Shulker.class);
        assertNull(shulker.getColor(), "an undyed shulker");
        shulker.setAttachedFace(BlockFace.WEST);
        assertEquals(4L, STATE.get(shulker.getEntityId() + "/attach_face"));
        assertEquals(BlockFace.WEST, shulker.getAttachedFace());
        shulker.setPeek(0.5f);
        assertEquals(0.5f, shulker.getPeek());
        Horse horse = fresh(Horse.class);
        horse.setColor(Horse.Color.CHESTNUT);
        horse.setStyle(Horse.Style.WHITE_DOTS);
        assertEquals(2L + 3L * 256, STATE.get(horse.getEntityId() + "/horse_variant"));
        assertThrows(IllegalArgumentException.class, () -> horse.setDomestication(101), "past the maximum");
        assertEquals(Horse.Variant.HORSE, horse.getVariant());
    }

    @Test
    @SuppressWarnings("deprecation")
    void standsVillagersAndBeesKeepTheirRules() throws Exception {
        ArmorStand stand = fresh(ArmorStand.class);
        stand.setDisabledSlots(EquipmentSlot.HEAD);
        // Each slot locks all three ways.
        assertEquals(16L + 4096L + 1048576L, STATE.get(stand.getEntityId() + "/stand_disabled"));
        assertTrue(stand.isSlotDisabled(EquipmentSlot.HEAD));
        stand.removeEquipmentLock(EquipmentSlot.HEAD, ArmorStand.LockType.ADDING);
        assertFalse(stand.hasEquipmentLock(EquipmentSlot.HEAD, ArmorStand.LockType.ADDING));
        assertTrue(stand.hasEquipmentLock(EquipmentSlot.HEAD, ArmorStand.LockType.REMOVING_OR_CHANGING));
        Villager villager = fresh(Villager.class);
        UUID who = new UUID(1, 2);
        Reputation rep = new Reputation();
        rep.setReputation(ReputationType.MAJOR_POSITIVE, 20);
        rep.setReputation(ReputationType.TRADING, 3);
        villager.setReputation(who, rep);
        assertEquals(who + ",major_positive,20;" + who + ",trading,3", STATE.get(villager.getEntityId() + "/gossips"));
        assertEquals(3, villager.getReputation(who).getReputation(ReputationType.TRADING));
        villager.clearReputations();
        assertTrue(villager.getReputations().isEmpty());
        assertThrows(IllegalArgumentException.class, () -> villager.setVillagerLevel(6));
        Bee bee = fresh(Bee.class);
        bee.setRollingOverride(TriState.TRUE);
        assertTrue(bee.isRolling());
        assertEquals(1L, STATE.get(bee.getEntityId() + "/rolling"));
        Zombie zombie = fresh(Zombie.class);
        zombie.setConversionTime(300);
        assertTrue(zombie.isConverting());
        assertEquals(300, zombie.getConversionTime());
        Frostbite frostbite = fresh(Frostbite.class);
        frostbite.setConversionTime(150);
        assertEquals(150L, STATE.get(frostbite.getEntityId() + "/drowned_conversion"));
        assertTrue(frostbite.isConverting());
        frostbite.setChargingAttack(true);
        assertEquals(1L, STATE.get(frostbite.getEntityId() + "/arms_raised"));
        ZombieVillager zv = fresh(ZombieVillager.class);
        zv.setConversionTime(200, false);
        assertEquals(200L, STATE.get(zv.getEntityId() + "/cure_time_quiet"));
        assertThrows(IllegalStateException.class, zv::getConversionTime, "the fake host has no cure logic");
    }

    @Test
    void linksBetweenEntitiesCrossTheHost() throws Exception {
        Llama head = fresh(Llama.class);
        String state = head.getEntityId() + "/";
        assertFalse(head.inCaravan());
        head.joinCaravan(head);
        assertEquals((long) head.getEntityId(), ((Number) STATE.get(state + "caravan_head")).longValue());
        assertTrue(head.inCaravan());
        head.leaveCaravan();
        assertFalse(head.inCaravan());
        UUID one = new UUID(5, 6);
        UUID two = new UUID(7, 8);
        Set<UUID> exempt = head.getCollidableExemptions();
        assertTrue(exempt.isEmpty() && exempt.add(one));
        assertEquals(one.toString(), STATE.get(state + "exempt"));
        STATE.put(state + "exemptions", one + "," + two);
        assertEquals(Set.of(one, two), exempt);
        assertFalse(exempt.add(one));
        assertTrue(exempt.remove(two));
        assertEquals(two.toString(), STATE.get(state + "unexempt"));
    }

    @Test
    void mannequinsAndWitherBarsCrossTheHostAsJsonAndNumbers() throws Exception {
        Mannequin m = fresh(Mannequin.class);
        UUID id = new UUID(3, 4);
        m.setProfile(ResolvableProfile.resolvableProfile().name("Alex").uuid(id)
                .addProperty(new ProfileProperty("textures", "abc", "sig")).build());
        String json = (String) STATE.get(m.getEntityId() + "/profile");
        assertTrue(json.contains("\"name\":\"Alex\"") && json.contains(id.toString()), json);
        assertEquals("Alex", m.getProfile().name());
        assertEquals(id, m.getProfile().uuid());
        assertEquals("sig", m.getProfile().properties().iterator().next().getSignature());
        m.setDescription(null);
        assertEquals("", STATE.get(m.getEntityId() + "/description"));
        assertNull(m.getDescription(), "a hidden label");
        m.setDescription(Component.text("Shop"));
        assertEquals(Component.text("Shop"), m.getDescription());
        m.setMainHand(MainHand.LEFT);
        assertEquals(0L, STATE.get(m.getEntityId() + "/main_hand"));
        assertEquals(MainHand.LEFT, m.getMainHand());
        SkinParts.Mutable parts = m.getSkinParts();
        assertEquals(0x7F, parts.getRaw(), "every layer shows when the host has none");
        parts.setHatsEnabled(false);
        m.setSkinParts(parts);
        assertEquals(0x3FL, STATE.get(m.getEntityId() + "/skin_parts"));
        assertThrows(IllegalArgumentException.class, () -> m.setPose(Pose.DYING));
        assertEquals(5, Mannequin.validPoses().size());
        Wither wither = fresh(Wither.class);
        BossBar bar = wither.getBossBar();
        assertEquals(BarColor.PURPLE, bar.getColor(), "purple before the host knows");
        bar.setColor(BarColor.GREEN);
        bar.setStyle(BarStyle.SEGMENTED_20);
        bar.addFlag(BarFlag.PLAY_BOSS_MUSIC);
        assertEquals(3L, STATE.get(wither.getEntityId() + "/bar_color"));
        assertEquals(4L, STATE.get(wither.getEntityId() + "/bar_style"));
        assertEquals(1L | 2L, STATE.get(wither.getEntityId() + "/bar_flags"));
        assertTrue(bar.hasFlag(BarFlag.DARKEN_SKY));
        assertThrows(IllegalArgumentException.class, () -> bar.setProgress(1.5));
        bar.setProgress(0.25);
        assertEquals(0.25, bar.getProgress());
        assertEquals(bar, wither.getBossBar());
    }

}
