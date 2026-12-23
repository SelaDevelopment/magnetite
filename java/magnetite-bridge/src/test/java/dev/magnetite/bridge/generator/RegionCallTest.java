package dev.magnetite.bridge.generator;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.nbt.Nbt;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.ListIterator;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Pig;
import org.bukkit.entity.Villager;
import org.bukkit.entity.minecart.StorageMinecart;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Test;

/** Runs calls of region entities on a thread that stands for the server thread. */
class RegionCallTest {

    private static final World WORLD = fake(World.class, (proxy, method, args) -> switch (method.getName()) {
        case "getMinHeight" -> -64;
        case "getMaxHeight" -> 320;
        case "hashCode" -> 7;
        case "equals" -> proxy == args[0];
        case "toString" -> "world";
        default -> throw new UnsupportedOperationException(method.getName());
    });

    private static final Attribute SPEED = fake(Attribute.class, (proxy, method, args) -> "speed");

    private static <T> T fake(Class<T> shape, InvocationHandler handler) {
        return shape.cast(Proxy.newProxyInstance(shape.getClassLoader(), new Class<?>[] {shape}, handler));
    }

    /** Entities that keep numbers in their saved data and only answer the serving thread. */
    private static final class Workshop implements HiddenEntities {
        final Thread server = Thread.currentThread();
        final Map<Object, Map<String, Object>> made = new HashMap<>();
        int count;

        private Map<String, Object> of(Object entity) {
            assertSame(server, Thread.currentThread());
            Map<String, Object> data = made.get(entity);
            assertTrue(data != null, "nothing asks an entity that was dropped");
            return data;
        }

        private Object number(Object entity, String key, String method, Object @Nullable [] args) {
            Map<String, Object> data = of(entity);
            if (method.startsWith("set")) {
                data.put(key, args[0]);
                return null;
            }
            return data.getOrDefault(key, method.contains("Level") || method.contains("Size") ? 1 : 1.0);
        }

        private Object view(Object entity, Class<?> shape) {
            return fake(shape, (proxy, method, args) -> switch (method.getName()) {
                case "getBaseValue", "setBaseValue" -> number(entity, "speed", method.getName(), args);
                case "getMaxStackSize", "setMaxStackSize" -> number(entity, "stack", method.getName(), args);
                case "getSize" -> 27;
                case "getItem" -> null;
                case "getHolder" -> entity;
                default -> throw new UnsupportedOperationException(method.getName());
            });
        }

        @Override
        public Entity make(World world, Map<String, Object> saved) {
            assertSame(server, Thread.currentThread());
            count++;
            Class<? extends Entity> shape = GenEntity.typeOf(NamespacedKey.fromString((String) saved.get("id")))
                    .getEntityClass();
            Entity entity = fake(shape, (proxy, method, args) -> switch (method.getName()) {
                case "hashCode" -> System.identityHashCode(proxy);
                case "equals" -> proxy == args[0];
                case "getVillagerLevel", "setVillagerLevel" -> number(proxy, "level", method.getName(), args);
                case "getAttribute" -> args[0] == SPEED ? view(proxy, AttributeInstance.class) : null;
                case "getInventory" -> view(proxy, Inventory.class);
                case "getEquipment" -> null;
                case "wakeup" -> throw new IllegalStateException("not asleep");
                case "shakeHead" -> of(proxy).put("Pos", new ArrayList<>(List.of(900.5, 70.0, 0.5)));
                case "sleep" -> made.remove(proxy) != null;
                case "copy" -> {
                    Map<String, Object> data = new HashMap<>(of(proxy));
                    data.put("UUID", Nbt.uuid(UUID.randomUUID()));
                    yield make(world, data);
                }
                default -> throw new UnsupportedOperationException(method.getName());
            });
            made.put(entity, new HashMap<>(saved));
            return entity;
        }

        @Override
        public boolean waits(Entity entity) {
            return made.containsKey(entity);
        }

        @Override
        public @Nullable Map<String, Object> save(Entity entity) {
            Map<String, Object> data = made.get(entity);
            return data == null ? null : new HashMap<>(data);
        }

        @Override
        public void drop(Entity entity) {
            made.remove(entity);
        }
    }

    private static GenLimitedRegion region(Workshop workshop) {
        RegionStore memory = RegionStore.memory();
        return new GenLimitedRegion(WORLD, 0, 0, -64, 320, null, null, null, new RegionStore() {
            @Override
            public Extras read(int chunkX, int chunkZ) {
                return memory.read(chunkX, chunkZ);
            }

            @Override
            public void write(int chunkX, int chunkZ, Extras extras) {
                memory.write(chunkX, chunkZ, extras);
            }

            @Override
            public @Nullable Growth tree(int x, int y, int z, String feature, long seed) {
                return null;
            }

            @Override
            public HiddenEntities hidden() {
                return workshop;
            }
        });
    }

    // Runs work like a generation worker while this thread serves its calls.
    private static <T> T work(Callable<T> work) throws Exception {
        FutureTask<T> task = new FutureTask<>(work);
        Thread worker = new Thread(task, "test worker");
        worker.start();
        long start = System.nanoTime();
        while (!task.isDone() && System.nanoTime() - start < TimeUnit.SECONDS.toNanos(20)) {
            RegionCalls.serve(Duration.ofMillis(5));
        }
        try {
            return task.get(1, TimeUnit.SECONDS);
        } catch (ExecutionException e) {
            if (e.getCause() instanceof Error failed) {
                throw failed;
            }
            throw e;
        }
    }

    // An entity of the region that is not added yet.
    private static <T extends Entity> T create(GenLimitedRegion region, Class<T> shape, String id) {
        Map<String, Object> data = Nbt.compound();
        data.put("id", "minecraft:" + id);
        data.put("Pos", new ArrayList<>(List.of(AT.getX(), AT.getY(), AT.getZ())));
        data.put("Rotation", new ArrayList<>(List.of(0f, 0f)));
        data.put("UUID", Nbt.uuid(UUID.randomUUID()));
        return shape.cast(GenEntity.of(region, new RegionStore.Saved(data)));
    }

    private static final Location AT = new Location(WORLD, 4.5, 70, 4.5);

    @Test
    void methodsOfOneKindChangeTheSavedData() throws Exception {
        Workshop workshop = new Workshop();
        GenLimitedRegion region = region(workshop);
        Villager villager = work(() -> {
            Villager v = region.addEntity(create(region, Villager.class, "villager"));
            v.setVillagerLevel(4);
            v.addScoreboardTag("smith");
            assertEquals(4, v.getVillagerLevel());
            return v;
        });
        assertEquals(2, workshop.count, "known methods need no entity");
        assertTrue(workshop.made.isEmpty(), "every hidden entity is gone");
        Map<String, Object> data = GenEntity.savedOf(villager).data;
        assertEquals(4, data.get("level"));
        assertEquals("minecraft:villager", data.get("id"));
        assertEquals(List.of("smith"), data.get("Tags"));
        assertEquals(1, region.getEntities().size());
    }

    @Test
    void viewsStayConnectedToTheirEntity() throws Exception {
        Workshop workshop = new Workshop();
        GenLimitedRegion region = region(workshop);
        work(() -> {
            Villager villager = create(region, Villager.class, "villager");
            AttributeInstance speed = villager.getAttribute(SPEED);
            speed.setBaseValue(0.25);
            assertEquals(0.25, speed.getBaseValue());
            assertEquals(0.25, GenEntity.savedOf(villager).data.get("speed"));
            assertEquals(speed, speed);
            assertNotEquals(speed, villager.getAttribute(SPEED));
            assertNull(villager.getAttribute(fake(Attribute.class, (proxy, method, args) -> "other")));

            StorageMinecart cart = create(region, StorageMinecart.class, "chest_minecart");
            Inventory chest = cart.getInventory();
            chest.setMaxStackSize(16);
            assertEquals(16, cart.getInventory().getMaxStackSize());
            assertSame(cart, chest.getHolder(), "the holder is the entity the plugin has");
            int slots = 0;
            for (ItemStack item : chest) {
                assertNull(item);
                slots++;
            }
            assertEquals(27, slots);
            ListIterator<ItemStack> last = chest.iterator(-1);
            assertFalse(last.hasNext());
            assertTrue(last.hasPrevious());
            return null;
        });
        assertTrue(workshop.made.isEmpty());
    }

    @Test
    void identityAndPlaceStayWithTheRegion() throws Exception {
        Workshop workshop = new Workshop();
        GenLimitedRegion region = region(workshop);
        work(() -> {
            Villager villager = region.addEntity(create(region, Villager.class, "villager"));
            UUID id = villager.getUniqueId();
            Pig rider = create(region, Pig.class, "pig");
            assertTrue(villager.addPassenger(rider));
            villager.setVillagerLevel(3);
            assertEquals(id, villager.getUniqueId());
            assertEquals(List.of(rider), villager.getPassengers());

            assertThrows(IllegalArgumentException.class, villager::shakeHead, "it may not leave the region");
            assertEquals(AT, villager.getLocation());

            Entity copy = villager.copy();
            assertNotSame(villager, copy);
            assertNotEquals(id, copy.getUniqueId());
            assertEquals(3, assertInstanceOf(Villager.class, copy).getVillagerLevel());
            assertEquals(List.of(villager, rider), region.getEntities(), "a copy is not added");

            assertTrue(villager.sleep(AT));
            assertFalse(villager.isValid(), "an entity that is gone afterwards is not saved");
            assertEquals(List.of(rider), region.getEntities(), "its rider stays");
            return null;
        });
        assertTrue(workshop.made.isEmpty());
    }

    @Test
    void entitiesRideEachOther() {
        RegionStore store = RegionStore.memory();
        GenLimitedRegion region = new GenLimitedRegion(WORLD, 0, 0, -64, 320, null, null, null, store);
        Pig pig = region.addEntity(create(region, Pig.class, "pig"));
        Villager rider = create(region, Villager.class, "villager");
        Pig top = create(region, Pig.class, "pig");
        assertThrows(IllegalArgumentException.class, () -> pig.addPassenger(pig));
        assertTrue(pig.addPassenger(rider));
        assertFalse(pig.addPassenger(rider), "it rides already");
        assertTrue(rider.addPassenger(top));
        assertFalse(top.addPassenger(pig), "nothing rides in a circle");
        assertSame(pig, rider.getVehicle());
        assertSame(rider, pig.getPassengers().getFirst());
        assertTrue(top.isInsideVehicle());
        assertEquals(List.of(pig, rider, top), region.getEntities());

        // Riders are saved inside the entity below them.
        region.breakLink();
        RegionStore.Extras kept = store.read(0, 0);
        assertEquals(1, kept.entities.size());
        Map<String, Object> data = kept.entities.getFirst().whole();
        RegionStore.Saved back = new RegionStore.Saved(Nbt.decodeCompound(Nbt.encode(data)));
        assertEquals("minecraft:villager", back.riders.getFirst().data.get("id"));
        assertEquals("minecraft:pig", back.riders.getFirst().riders.getFirst().data.get("id"));

        // A later region sees them and lets them go.
        GenLimitedRegion next = new GenLimitedRegion(WORLD, 0, 0, -64, 320, null, null, null, store);
        Entity below = next.getEntities().getFirst();
        Entity above = below.getPassengers().getFirst();
        assertTrue(above.eject());
        assertFalse(above.eject());
        assertTrue(above.leaveVehicle());
        assertTrue(below.isEmpty());
        assertEquals(3, next.getEntities().size(), "nothing is lost");
        assertTrue(below.addPassenger(above));
        below.remove();
        assertEquals(2, next.getEntities().size(), "riders outlive what they ride");
        assertNull(above.getVehicle());
        next.breakLink();
        assertEquals(2, store.read(0, 0).entities.size());
    }

    @Test
    void failuresReachThePlugin() throws Exception {
        Workshop workshop = new Workshop();
        GenLimitedRegion region = region(workshop);
        work(() -> {
            Villager villager = create(region, Villager.class, "villager");
            assertEquals("not asleep", assertThrows(IllegalStateException.class, villager::wakeup).getMessage());
            int before = workshop.count;
            assertThrows(UnsupportedOperationException.class, () -> villager.damage(1));
            assertThrows(UnsupportedOperationException.class, () -> villager.spawnAt(AT));
            assertThrows(UnsupportedOperationException.class, () -> villager.copy(AT));
            Entity other = create(region, Pig.class, "pig");
            assertThrows(UnsupportedOperationException.class, () -> villager.setLeashHolder(other));
            assertEquals(before, workshop.count, "refused before the server thread hears of it");
            return null;
        });
        assertTrue(workshop.made.isEmpty());
    }

    @Test
    void nobodyWaitsForeverForTheServerThread() throws Exception {
        AtomicBoolean ran = new AtomicBoolean();
        FutureTask<Void> worker = new FutureTask<>(() -> {
            assertThrows(IllegalStateException.class, () -> RegionCalls.run(() -> {
                ran.set(true);
                return 1;
            }, Duration.ofMillis(20)));
            long start = System.nanoTime();
            assertThrows(IllegalStateException.class, () -> RegionCalls.run(() -> 1, Duration.ofMinutes(5)));
            assertTrue(System.nanoTime() - start < TimeUnit.MINUTES.toNanos(1), "later calls fail at once");
            return null;
        });
        new Thread(worker, "test worker").start();
        worker.get(2, TimeUnit.MINUTES);
        assertFalse(RegionCalls.serve(Duration.ofMillis(5)));
        assertFalse(ran.get(), "a call nobody waits for never runs");
        assertEquals(5, work(() -> {
            try {
                return RegionCalls.run(() -> 5, RegionCalls.LONGEST);
            } catch (Throwable e) {
                throw new AssertionError(e);
            }
        }));
    }
}
