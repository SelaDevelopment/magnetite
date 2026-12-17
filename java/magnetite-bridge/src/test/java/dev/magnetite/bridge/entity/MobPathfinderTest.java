package dev.magnetite.bridge.entity;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.entity.Pathfinder;
import dev.magnetite.bridge.NativeTable;
import dev.magnetite.bridge.Wire;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Location;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Mob;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

/** The pathfinder of a mob over a fake host. */
@SuppressWarnings("restricted")
class MobPathfinderTest {

    private static final int ID = 12;
    // Next node and the target and two nodes of four numbers.
    private static final int[] WAY = {0, 1, 4, 64, 5, 3, 64, 5, 2, 4, 64, 5, 2};

    private static final boolean[] RULES = new boolean[3];
    private static final List<String> ASKED = new ArrayList<>();
    private static int[] walked = {};

    private static Object previous;
    private static Field current;

    private final Mob mob = (Mob) Proxy.newProxyInstance(Mob.class.getClassLoader(), new Class<?>[] {Mob.class},
            (self, method, args) -> null);
    private final Pathfinder paths = new MobPathfinder(mob, ID);

    @BeforeAll
    static void install() throws Exception {
        current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        previous = current.get(null);
        MethodHandle[] downcalls = new MethodHandle[NativeTable.Slot.values().length];
        downcalls[NativeTable.Slot.HOST_CALL.index()] = MethodHandles.lookup().findStatic(MobPathfinderTest.class,
                "host", MethodType.methodType(int.class, int.class, int.class, MemorySegment.class, int.class,
                        MemorySegment.class, int.class));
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

    @BeforeEach
    void clear() {
        ASKED.clear();
        walked = new int[0];
    }

    private static int answer(Wire.Writer w, MemorySegment out, int capacity) {
        byte[] bytes = w.toBytes();
        if (bytes.length <= capacity) {
            MemorySegment.copy(bytes, 0, out.reinterpret(capacity), JAVA_BYTE, 0, bytes.length);
        }
        return bytes.length;
    }

    // The fake host.
    static int host(int op, int world, MemorySegment in, int length, MemorySegment out, int capacity) {
        Wire.Reader r = new Wire.Reader(in.reinterpret(Math.max(length, 1)).asSlice(0, length).toArray(JAVA_BYTE));
        assertEquals(ID, r.i32());
        int kind = r.i32();
        Wire.Writer w = new Wire.Writer();
        if (op == EntityHost.ACT) {
            long[] args = new long[r.i32()];
            for (int i = 0; i < args.length; i++) {
                args[i] = r.i64();
            }
            switch (kind) {
                case EntityHost.PATH_STOP -> walked = new int[0];
                case EntityHost.PATH_RULE -> RULES[(int) args[0]] = args[1] != 0;
                case EntityHost.PATH_FOLLOW -> {
                    ASKED.add("speed " + Double.longBitsToDouble(args[0]));
                    walked = new int[args.length - 1];
                    for (int i = 0; i < walked.length; i++) {
                        walked[i] = (int) args[i + 1];
                    }
                }
                default -> throw new AssertionError("action " + kind);
            }
            return answer(w, out, capacity);
        }
        switch (kind) {
            case EntityHost.Q_PATH_RULES -> {
                for (boolean on : RULES) {
                    w.i32(on ? 1 : 0);
                }
            }
            case EntityHost.Q_PATH -> numbers(w, walked);
            case EntityHost.Q_FIND_PATH -> {
                ASKED.add(r.i32() + " " + r.i32() + " " + r.i32() + " reach " + r.i32() + " of " + r.i32());
                numbers(w, WAY);
            }
            default -> throw new AssertionError("query " + kind);
        }
        return answer(w, out, capacity);
    }

    private static void numbers(Wire.Writer w, int[] all) {
        w.i32(all.length);
        for (int n : all) {
            w.i32(n);
        }
    }

    @Test
    void aPathToAPlaceIsPlannedAndWalked() {
        Pathfinder.PathResult path = paths.findPath(new Location(null, 4.7, 64.2, 5.9), 2);
        assertEquals(List.of("4 64 5 reach 2 of -1"), ASKED);
        assertNotNull(path);
        assertEquals(List.of(new Location(null, 3, 64, 5), new Location(null, 4, 64, 5)), path.getPoints());
        assertEquals(new Location(null, 4, 64, 5), path.getFinalPoint());
        assertEquals(new Location(null, 3, 64, 5), path.getNextPoint());
        assertTrue(path.canReachFinalPoint());
        assertFalse(paths.hasPath());
        assertNull(paths.getCurrentPath());
        assertTrue(paths.moveTo(path, 1.5));
        assertEquals("speed 1.5", ASKED.getLast());
        assertTrue(paths.hasPath());
        assertEquals(path.getPoints(), paths.getCurrentPath().getPoints());
        paths.stopPathfinding();
        assertFalse(paths.hasPath());
    }

    @Test
    void aPathToAnEntityNamesIt() {
        Entity target = (Entity) Proxy.newProxyInstance(Entity.class.getClassLoader(), new Class<?>[] {Entity.class},
                (self, method, args) -> switch (method.getName()) {
                    case "getLocation" -> new Location(null, 1.5, 70, -0.5);
                    case "getEntityId" -> 99;
                    default -> null;
                });
        assertNotNull(paths.findPath(target, 0));
        assertEquals(List.of("1 70 -1 reach 0 of 99"), ASKED);
    }

    @Test
    void wrongPathsAreRefused() {
        Location at = new Location(null, 0, 0, 0);
        assertThrows(IllegalArgumentException.class, () -> paths.findPath(at, -1));
        assertThrows(IllegalArgumentException.class, () -> paths.findPath((Location) null, 1));
        assertThrows(IllegalArgumentException.class, () -> paths.findPath((Entity) null, 1));
        assertThrows(IllegalArgumentException.class, () -> paths.moveTo((Pathfinder.PathResult) null, 1));
        assertEquals(List.of(), ASKED);
    }

    @Test
    void theRulesOfTheMobChangeOneByOne() {
        paths.setCanOpenDoors(true);
        assertTrue(paths.canOpenDoors());
        assertFalse(paths.canPassDoors());
        paths.setCanPassDoors(true);
        paths.setCanFloat(true);
        paths.setCanOpenDoors(false);
        assertFalse(paths.canOpenDoors());
        assertTrue(paths.canPassDoors());
        assertTrue(paths.canFloat());
    }
}
