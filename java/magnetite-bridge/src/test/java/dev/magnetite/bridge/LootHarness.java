package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.loot.LootContextKey;
import io.papermc.paper.loot.LootContextKeys;
import io.papermc.paper.math.Position;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;
import java.util.Random;
import java.util.Set;
import java.util.function.Consumer;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.Player;
import org.bukkit.event.EventPriority;
import org.bukkit.event.HandlerList;
import org.bukkit.event.Listener;
import org.bukkit.event.world.LootGenerateEvent;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootContext;
import org.bukkit.loot.LootTable;
import org.bukkit.plugin.Plugin;

/** Loot tables with their context keys, plugin randoms and the loot event against a fake host. */
final class LootHarness {

    private static final int STEVE = 7;
    private static final int LOOT_GENERATE = 144;

    private final HookEventHarness.OnServer server;
    private final Plugin plugin;
    private final Listener owner = new Listener() { };
    private final Player steve;
    private final World world = Bukkit.getWorlds().getFirst();
    private final LootTable chest = table("chests/simple_dungeon");
    private final LootTable cow = table("entities/cow");

    // What the fake host saw and answers.
    private final List<byte[]> rolls = new ArrayList<>();
    private final List<String> draws = new ArrayList<>();
    private List<ItemStack> rolled = List.of();
    private boolean drawing;

    private LootHarness(HookEventHarness.OnServer server, Plugin plugin, Player steve) {
        this.server = server;
        this.plugin = plugin;
        this.steve = steve;
    }

    private static LootTable table(String key) {
        LootTable table = Bukkit.getLootTable(NamespacedKey.minecraft(key));
        assertNotNull(table);
        return table;
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        Field current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        Object previous = current.get(null);
        current.set(null, MenuViewHarness.withHostCall((NativeTable) previous));
        LootHarness h = new LootHarness(server, plugin, steve);
        FakeRust.loot = h::answer;
        try {
            server.run(() -> {
                h.contextKeys();
                h.rollsSendEveryKey();
                h.pluginRandomIsDrawnLive();
                h.fillsFireTheEvent();
                h.longAnswersRunOnce();
                return null;
            });
            h.naturalFillsFireTheEvent();
        } finally {
            current.set(null, previous);
            FakeRust.loot = request -> null;
            server.run(() -> {
                HandlerList.unregisterAll(h.owner);
                return null;
            });
        }
    }

    // The loot op of a server, with the sets of the two tables as vanilla has them.
    private byte[] answer(byte[] request) {
        Wire.Reader in = new Wire.Reader(request);
        String table = in.text();
        return switch (in.i32()) {
            case 0 -> {
                rolls.add(request);
                draw(in.i64());
                yield items(new Wire.Writer(), rolled).toBytes();
            }
            case 1 -> {
                draw(in.i64());
                List<Integer> free = new ArrayList<>();
                for (int n = in.i32(); n > 0; n--) {
                    free.add(in.i32());
                }
                int n = in.i32();
                Wire.Writer out = new Wire.Writer().i32(n);
                for (int i = 0; i < n; i++) {
                    out.i32(free.get(free.size() - 1 - i)).bytes(in.bytes());
                }
                yield out.toBytes();
            }
            case 2 -> table.contains("entities/")
                    ? keys("entity", List.of("this_entity", "origin", "damage_source"),
                            List.of("this_entity", "origin", "damage_source", "attacking_entity"))
                    : keys("chest", List.of("origin"), List.of("origin", "this_entity", "container"));
            case 3 -> {
                int fill = in.i32();
                draws.add(fill + " " + in.i32() + " " + in.i64());
                yield fill == 99 ? null : new Wire.Writer().i64(1).toBytes();
            }
            default -> null;
        };
    }

    private static byte[] keys(String name, List<String> required, List<String> allowed) {
        Wire.Writer out = new Wire.Writer().text(name);
        for (List<String> list : List.of(required, allowed)) {
            out.i32(list.size());
            list.forEach(k -> out.text("minecraft:" + k));
        }
        return out.toBytes();
    }

    // Draws an int, a float and a coin through the stub of a request, like a roll would.
    @SuppressWarnings("restricted")
    private void draw(long address) {
        if (address == 0 || !drawing) {
            return;
        }
        MethodHandle stub = Linker.nativeLinker().downcallHandle(MemorySegment.ofAddress(address),
                FunctionDescriptor.of(JAVA_LONG, JAVA_INT, JAVA_INT));
        try {
            long a = (long) stub.invokeExact(0, 100);
            long b = (long) stub.invokeExact(1, 0);
            long c = (long) stub.invokeExact(2, 0);
            draws.add(a + " " + Float.intBitsToFloat((int) b) + " " + (c != 0));
        } catch (Throwable t) {
            throw new IllegalStateException(t);
        }
    }

    // The same draws straight from a random.
    private static String drawn(Random r) {
        return r.nextInt(100) + " " + r.nextFloat() + " " + r.nextBoolean();
    }

    private static Wire.Writer items(Wire.Writer out, List<ItemStack> stacks) {
        out.i32(stacks.size());
        stacks.forEach(s -> out.bytes(ItemCodec.encode(s)));
        return out;
    }

    private LootContext.Builder at(double x, double y, double z) {
        return LootContext.builder(world).with(LootContextKeys.ORIGIN, Position.fine(x, y, z));
    }

    private void contextKeys() {
        assertEquals(Set.of(LootContextKeys.ORIGIN), chest.requiredContextKeys());
        assertEquals(Set.of(LootContextKeys.ORIGIN, LootContextKeys.THIS_ENTITY), chest.allowedContextKeys(),
                "the container key has no API key");
        Set<LootContextKey> keys = cow.requiredContextKeys();
        assertEquals(Set.of(LootContextKeys.THIS_ENTITY, LootContextKeys.ORIGIN, LootContextKeys.DAMAGE_SOURCE), keys);
        assertThrows(UnsupportedOperationException.class, () -> keys.remove(LootContextKeys.ORIGIN));
        LootContext plain = at(1, 64, 1).build();
        assertTrue(chest.isValidContext(plain));
        assertFalse(cow.isValidContext(plain));
        assertThrows(IllegalArgumentException.class, () -> chest.isValidContext((LootContext) null));
        IllegalArgumentException missing = assertThrows(IllegalArgumentException.class, () -> cow.populateLoot(plain));
        assertTrue(missing.getMessage().startsWith("Missing required parameters: ["), missing.getMessage());
        assertTrue(missing.getMessage().contains("<parameter minecraft:this_entity>"), missing.getMessage());
        assertFalse(missing.getMessage().contains("minecraft:origin"), missing.getMessage());
        assertEquals(chest, table("chests/simple_dungeon"));
        assertEquals(chest.hashCode(), chest.getKey().hashCode());
    }

    private void rollsSendEveryKey() {
        rolls.clear();
        rolled = List.of(new ItemStack(Material.STONE, 3), ItemStack.empty(), new ItemStack(Material.GOLD_BLOCK));
        DamageSource hit = DamageSource.builder(DamageType.PLAYER_ATTACK).withCausingEntity(steve)
                .withDirectEntity(steve).build();
        LootContext context = at(1.5, 64, 2.5).luck(2f).with(LootContextKeys.THIS_ENTITY, steve)
                .with(LootContextKeys.DAMAGE_SOURCE, hit).with(LootContextKeys.ATTACKING_ENTITY, steve)
                .with(LootContextKeys.EXPLOSION_RADIUS, 4f).with(LootContextKeys.TOOL, new ItemStack(Material.STONE))
                .build();
        Collection<ItemStack> loot = cow.populateLoot(context);
        assertEquals(List.of(Material.STONE, Material.GOLD_BLOCK), loot.stream().map(ItemStack::getType).toList(),
                "empty stacks are left out");
        assertEquals(3, loot.iterator().next().getAmount());
        Wire.Reader in = new Wire.Reader(rolls.getFirst());
        assertEquals("minecraft:entities/cow", in.text());
        assertEquals(0, in.i32());
        assertEquals(0, in.i64(), "no plugin random");
        assertEquals(1, in.i32());
        assertEquals(1.5, Double.longBitsToDouble(in.i64()));
        assertEquals(64.0, Double.longBitsToDouble(in.i64()));
        assertEquals(2.5, Double.longBitsToDouble(in.i64()));
        for (int i = 0; i < 2; i++) {
            assertEquals(STEVE, in.i32());
            assertEquals("minecraft:player", in.text());
        }
        for (int i = 0; i < 4; i++) {
            assertEquals(-1, in.i32());
        }
        assertEquals(1, in.i32());
        assertEquals("minecraft:player_attack", in.text());
        for (int i = 0; i < 2; i++) {
            assertEquals(STEVE, in.i32());
            assertEquals("minecraft:player", in.text());
        }
        assertEquals(2.0, Double.longBitsToDouble(in.i64()));
        assertEquals(0, in.i32(), "the tool is not a key of entity tables");
        assertEquals(-1, in.i32());
        assertEquals(0, in.i32());
        assertEquals(0, in.i32(), "neither is the explosion radius");
        assertEquals(0, in.i32());
        assertEquals(-1, in.i32());
        assertEquals(0, in.i32());
        assertFalse(in.hasMore());
    }

    private void pluginRandomIsDrawnLive() {
        drawing = true;
        draws.clear();
        Random own = new Random(5);
        chest.populateLoot(at(0, 64, 0).withRandom(own).build());
        chest.populateLoot(at(0, 64, 0).withRandom(own).build());
        Random same = new Random(5);
        assertEquals(List.of(drawn(same), drawn(same)), draws, "each draw is one call of the plugin random");
        assertEquals(same.nextLong(), own.nextLong(), "the random went on by exactly these draws");

        // A roll inside a draw keeps its own random, and the outer one goes on afterwards.
        draws.clear();
        Random outer = new Random(8) {
            private static final long serialVersionUID = 1L;

            @Override
            public float nextFloat() {
                chest.populateLoot(at(0, 64, 0).withRandom(new Random(9)).build());
                return super.nextFloat();
            }
        };
        chest.populateLoot(at(0, 64, 0).withRandom(outer).build());
        assertEquals(List.of(drawn(new Random(9)), drawn(new Random(8))), draws);

        Random broken = new Random(1) {
            private static final long serialVersionUID = 1L;

            @Override
            public float nextFloat() {
                throw new IllegalStateException("no floats today");
            }
        };
        LootContext bad = at(0, 64, 0).withRandom(broken).build();
        IllegalStateException thrown = assertThrows(IllegalStateException.class, () -> chest.populateLoot(bad));
        assertEquals("no floats today", thrown.getMessage(), "the failure of a random reaches the plugin");
        drawing = false;
    }

    private void listen(Consumer<LootGenerateEvent> what) {
        HandlerList.unregisterAll(owner);
        Bukkit.getPluginManager().registerEvent(LootGenerateEvent.class, owner, EventPriority.NORMAL, (l, e) -> {
            if (e instanceof LootGenerateEvent loot) {
                what.accept(loot);
            }
        }, plugin);
    }

    private static Inventory box() {
        Inventory box = Bukkit.createInventory(null, 9);
        box.setItem(0, new ItemStack(Material.GOLD_BLOCK));
        return box;
    }

    private void fillsFireTheEvent() {
        rolled = List.of(new ItemStack(Material.STONE, 3));
        List<LootGenerateEvent> heard = new ArrayList<>();
        Random own = new Random(5);
        LootContext context = at(3, 64, 3).withRandom(own).with(LootContextKeys.THIS_ENTITY, steve).build();
        listen(e -> {
            heard.add(e);
            e.setLoot(List.of(new ItemStack(Material.GOLD_BLOCK), new ItemStack(Material.STONE)));
        });
        Inventory box = box();
        chest.fillInventory(box, context);
        assertEquals(Material.GOLD_BLOCK, box.getItem(0).getType(), "taken slots are left alone");
        assertEquals(Material.GOLD_BLOCK, box.getItem(8).getType(), "the changed loot is placed where Rust says");
        assertEquals(Material.STONE, box.getItem(7).getType());
        LootGenerateEvent e = heard.getFirst();
        assertTrue(e.isPlugin());
        assertSame(world, e.getWorld());
        assertSame(steve, e.getEntity());
        assertNull(e.getInventoryHolder());
        assertEquals(chest, e.getLootTable());
        assertEquals(3.0, e.getLootContext().get(LootContextKeys.ORIGIN).x());
        Random shown = e.getLootContext().getRandom();
        assertNotNull(shown);
        Random same = new Random(5);
        assertEquals(same.nextInt(50), shown.nextInt(50), "the event context draws from the plugin random");
        assertEquals(same.nextGaussian(), shown.nextGaussian());
        assertEquals(same.nextLong(), own.nextLong());
        assertThrows(IllegalArgumentException.class, () -> shown.nextInt(4, 4));

        listen(event -> event.setCancelled(true));
        Inventory empty = box();
        chest.fillInventory(empty, at(3, 64, 3).build());
        assertNull(empty.getItem(8), "a cancelled event places nothing");
        HandlerList.unregisterAll(owner);
    }

    // An answer longer than the first buffer is asked for again with the same request.
    private void longAnswersRunOnce() {
        rolls.clear();
        List<ItemStack> many = new ArrayList<>();
        for (int i = 0; i < 1200; i++) {
            many.add(new ItemStack(Material.STONE));
        }
        rolled = many;
        assertEquals(1200, chest.populateLoot(at(0, 64, 0).build()).size());
        assertEquals(2, rolls.size(), "Rust keeps the first answer for the second call");
        assertTrue(Arrays.equals(rolls.get(0), rolls.get(1)));
    }

    private static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    // The payload Rust builds for a container fill of a block or an entity.
    private static Wire.Writer payload(int fill, int opener, Consumer<Wire.Writer> holder, List<ItemStack> loot) {
        Wire.Writer w = new Wire.Writer().i32(0).text("minecraft:chests/simple_dungeon").i32(fill).i32(opener);
        holder.accept(w);
        dbl(dbl(dbl(w, 4.5), 65.5), 4.5);
        return items(dbl(w, 1.5), loot);
    }

    private void naturalFillsFireTheEvent() throws Exception {
        List<String> heard = new ArrayList<>();
        Consumer<Wire.Writer> block = w -> w.i32(0).i32(4).i32(65).i32(4);
        List<ItemStack> loot = List.of(new ItemStack(Material.STONE, 3), new ItemStack(Material.GOLD_BLOCK));
        server.run(() -> {
            draws.clear();
            listen(e -> {
                InventoryHolder holder = e.getInventoryHolder();
                heard.add(e.getLootTable() + " " + e.isPlugin() + " " + (e.getEntity() == steve) + " "
                        + e.getLootContext().getLuck() + " " + e.getLoot().size() + " " + (holder == null));
                assertEquals(1, e.getLootContext().getRandom().nextInt(3), "draws come from the running fill");
                e.getLoot().removeFirst();
            });
            return null;
        });
        byte[] changed = fire(payload(12, STEVE, block, loot).toBytes(), 256);
        Wire.Reader in = new Wire.Reader(Arrays.copyOfRange(changed, 1, changed.length));
        assertEquals(0, changed[0]);
        assertEquals(1, in.i32(), "the plugin took one stack out");
        assertEquals(Material.GOLD_BLOCK, ItemCodec.decode(in.bytes()).getType());
        assertEquals("12 0 3", draws.getFirst(), "the fill number travels with the draw");
        assertTrue(heard.getFirst().startsWith("minecraft:chests/simple_dungeon false true 1.5 2 "), heard.getFirst());

        // A fill that is over no longer has a random, the context then uses one of its own.
        fireQuietly(payload(99, -1, w -> dbl(dbl(dbl(w.i32(1).i32(901).text("minecraft:chest_minecart"), 1), 64), 1),
                loot));

        // A long answer is kept for the retry, so the listener runs once.
        server.run(() -> {
            heard.clear();
            listen(e -> {
                heard.add("long");
                List<ItemStack> many = new ArrayList<>();
                for (int i = 0; i < 1200; i++) {
                    many.add(new ItemStack(Material.STONE));
                }
                e.setLoot(many);
            });
            return null;
        });
        byte[] request = payload(13, -1, block, loot).toBytes();
        try (Arena arena = Arena.ofShared()) {
            MemorySegment given = arena.allocateFrom(JAVA_BYTE, request);
            MemorySegment small = arena.allocate(64);
            int length = (Integer) server.run(
                    () -> Upcalls.event(LOOT_GENERATE, given, request.length, small, 64));
            assertTrue(length > 1200, "the full length comes back");
            MemorySegment whole = arena.allocate(length);
            assertEquals(length, server.run(
                    () -> Upcalls.event(LOOT_GENERATE, given, request.length, whole, length)));
            assertEquals(List.of("long"), heard);
            Wire.Reader kept = new Wire.Reader(whole.asSlice(1, length - 1).toArray(JAVA_BYTE));
            assertEquals(1200, kept.i32());
        }

        server.run(() -> {
            listen(e -> e.setCancelled(true));
            return null;
        });
        byte[] cancelled = fire(payload(14, -1, block, loot).toBytes(), 256);
        assertTrue(cancelled.length == 1 && cancelled[0] == 1, "a cancelled fill places nothing");
    }

    private void fireQuietly(Wire.Writer payload) throws Exception {
        List<Integer> drawn = new ArrayList<>();
        server.run(() -> {
            listen(e -> {
                Random r = e.getLootContext().getRandom();
                drawn.add(r.nextInt(5));
                drawn.add(r.nextInt(5));
            });
            return null;
        });
        int before = draws.size();
        fire(payload.toBytes(), 256);
        assertEquals(2, drawn.size());
        assertEquals(before + 1, draws.size(), "Rust is asked once, then the spare random serves");
    }

    private byte[] fire(byte[] bytes, int capacity) throws Exception {
        try (Arena arena = Arena.ofShared()) {
            MemorySegment out = arena.allocate(capacity);
            MemorySegment in = arena.allocateFrom(JAVA_BYTE, bytes);
            int n = (Integer) server.run(() -> Upcalls.event(LOOT_GENERATE, in, bytes.length, out, capacity));
            return n <= 0 ? new byte[0] : out.asSlice(0, Math.min(n, capacity)).toArray(JAVA_BYTE);
        }
    }
}
