package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

import com.destroystokyo.paper.event.block.BlockDestroyEvent;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.world.StateBlockData;
import io.papermc.paper.event.block.BlockBreakBlockEvent;
import io.papermc.paper.event.block.BlockBreakProgressUpdateEvent;
import io.papermc.paper.event.block.BlockFailedDispenseEvent;
import io.papermc.paper.event.block.BlockPreDispenseEvent;
import io.papermc.paper.event.block.CompostItemEvent;
import io.papermc.paper.event.block.PlayerShearBlockEvent;
import io.papermc.paper.event.entity.EntityCompostItemEvent;
import io.papermc.paper.event.player.PlayerFlowerPotManipulateEvent;
import io.papermc.paper.event.player.PlayerInsertLecternBookEvent;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.Consumer;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.EventPriority;
import org.bukkit.event.HandlerList;
import org.bukkit.event.Listener;
import org.bukkit.event.block.BellResonateEvent;
import org.bukkit.event.block.BellRingEvent;
import org.bukkit.event.block.BlockDamageAbortEvent;
import org.bukkit.event.block.BlockDispenseLootEvent;
import org.bukkit.event.block.BlockFromToEvent;
import org.bukkit.event.block.BlockMultiPlaceEvent;
import org.bukkit.event.block.BlockPlaceEvent;
import org.bukkit.event.block.CauldronLevelChangeEvent;
import org.bukkit.event.block.SculkBloomEvent;
import org.bukkit.event.block.TNTPrimeEvent;
import org.bukkit.event.player.PlayerHarvestBlockEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;

/** Payloads of the block events as Rust builds them. */
class BlockEventHarness {

    static final int STONE = 1;
    private static final int GRASS = 3;
    static final int STEVE = 7;
    static final byte[] STONES = ItemCodec.encode(new ItemStack(Material.STONE, 3));
    static final byte[] GOLD = ItemCodec.encode(new ItemStack(Material.GOLD_BLOCK));

    final HookEventHarness.OnServer server;
    private final Plugin plugin;
    private final Listener owner = new Listener() { };
    final List<String> seen = new ArrayList<>();

    BlockEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        this.server = server;
        this.plugin = plugin;
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("AdapterBase");
        assertNotNull(plugin);
        BlockEventHarness h = new BlockEventHarness(server, plugin);
        try {
            h.placedBlocksShowWhatTheyReplace();
            h.bellsAndTnt();
            h.destroyedBlocks();
            h.cauldronsAndComposters();
            h.potsLecternsAndHarvests();
            h.dispensersAndLoot();
            h.diggingWithoutBreaking();
            h.fluidsNameTheirDirection();
        } finally {
            h.forget();
        }
    }

    // Takes every listener of this harness off.
    final void forget() throws Exception {
        server.run(() -> {
            HandlerList.unregisterAll(owner);
            return null;
        });
    }

    final <E extends Event> void on(Class<E> type, Consumer<E> body) throws Exception {
        server.run(() -> {
            Bukkit.getPluginManager().registerEvent(type, owner, EventPriority.NORMAL, (l, event) -> {
                if (type.isInstance(event)) {
                    body.accept(type.cast(event));
                }
            }, plugin);
            return null;
        });
    }

    final byte[] fire(int kind, Wire.Writer payload) throws Exception {
        byte[] bytes = payload.toBytes();
        try (Arena arena = Arena.ofShared()) {
            MemorySegment out = arena.allocate(512);
            MemorySegment in = arena.allocateFrom(JAVA_BYTE, bytes);
            int n = (Integer) server.run(() -> Upcalls.event(kind, in, bytes.length, out, 512));
            return n <= 0 ? new byte[0] : out.asSlice(0, n).toArray(JAVA_BYTE);
        }
    }

    // The answer behind the flag byte.
    static Wire.Reader rest(byte[] bytes) {
        return new Wire.Reader(Arrays.copyOfRange(bytes, 1, bytes.length));
    }

    // The world and a block in it.
    static Wire.Writer at(int x, int y, int z) {
        return new Wire.Writer().i32(0).i32(x).i32(y).i32(z);
    }

    static String spot(Block b) {
        return b.getX() + " " + b.getY() + " " + b.getZ();
    }

    final void expect(String... lines) {
        assertEquals(List.of(lines), seen);
        seen.clear();
    }

    static void refuse(Event event) {
        ((Cancellable) event).setCancelled(true);
    }

    static int amount(Wire.Reader in) {
        return ItemCodec.decode(in.bytes()).getAmount();
    }

    private void placedBlocksShowWhatTheyReplace() throws Exception {
        on(BlockPlaceEvent.class, e -> {
            BlockState old = e.getBlockReplacedState();
            seen.add(e.getBlockPlaced().getType() + " over " + old.getType() + " now " + old.getBlock().getType());
            if (e instanceof BlockMultiPlaceEvent multi) {
                BlockState other = multi.getReplacedBlockStates().get(1);
                seen.add("and " + spot(other.getBlock()) + " " + other.getType());
            }
        });
        Wire.Writer one = new Wire.Writer().i32(STEVE).i32(1).i32(64).i32(1).i32(STONE).i32(GRASS);
        one.i32(1).i32(63).i32(1).i32(0).bytes(STONES);
        // The host shows the placed block while the event runs.
        FakeRust.BLOCKS.put(FakeRust.blockKey(1, 64, 1), STONE);
        fire(17, one);
        expect("STONE over " + name(GRASS) + " now STONE");
        fire(17, one.i32(1).i32(65).i32(1).i32(STONE).i32(GRASS));
        expect("STONE over " + name(GRASS) + " now STONE", "and 1 65 1 " + name(GRASS));
        FakeRust.BLOCKS.remove(FakeRust.blockKey(1, 64, 1));
    }

    private String name(int state) throws Exception {
        return (String) server.run(() -> StateBlockData.ofState(state).getMaterial().name());
    }

    private void bellsAndTnt() throws Exception {
        on(BellRingEvent.class, e -> {
            seen.add("bell " + spot(e.getBlock()) + " " + e.getDirection() + " " + e.getEntity().getName());
            refuse(e);
        });
        on(BellResonateEvent.class, e -> {
            seen.add("resonate " + e.getResonatedEntities().size());
            e.getResonatedEntities().clear();
        });
        on(TNTPrimeEvent.class, e -> {
            seen.add("tnt " + e.getCause() + " " + (e.getPrimingBlock() == null ? "-" : spot(e.getPrimingBlock())));
            e.setCancelled(e.getCause() == TNTPrimeEvent.PrimeCause.DISPENSER);
        });
        Class<? extends Event> older = Class.forName("com.destroystokyo.paper.event.block.TNTPrimeEvent")
                .asSubclass(Event.class);
        Method reason = older.getMethod("getReason");
        on(older, e -> seen.add("older " + read(reason, e)));
        assertEquals(1, fire(174, at(1, 2, 3).i32(2).i32(STEVE))[0]);
        assertEquals(0, rest(fire(175, at(1, 2, 3).i32(1).i32(STEVE))).i32(), "nobody glows");
        assertEquals(0, fire(176, at(1, 2, 3).text("PLAYER").i32(STEVE).i32(0))[0]);
        assertEquals(1, fire(176, at(1, 2, 3).text("DISPENSER").i32(-1).i32(1).i32(4).i32(5).i32(6))[0]);
        assertEquals(0, fire(176, at(1, 2, 3).text("FIRE").i32(-1).i32(0))[0]);
        expect("bell 1 2 3 NORTH Steve", "resonate 1", "tnt PLAYER -", "tnt DISPENSER 4 5 6", "tnt FIRE -",
                "older FIRE");
    }

    // Reads an event class that is going away without naming it in code.
    private static Object read(Method getter, Object from) {
        try {
            return getter.invoke(from);
        } catch (ReflectiveOperationException e) {
            throw new AssertionError(e);
        }
    }

    private void destroyedBlocks() throws Exception {
        on(BlockDestroyEvent.class, e -> {
            seen.add("destroy " + e.getNewState().getMaterial() + " " + e.getExpToDrop() + " " + e.willDrop());
            e.setExpToDrop(9);
            e.setWillDrop(false);
            e.setPlayEffect(false);
        });
        on(BlockBreakBlockEvent.class, e -> {
            seen.add("break by " + spot(e.getSource()) + " " + e.getDrops().getFirst().getAmount());
            e.getDrops().clear();
            e.setExpToDrop(4);
        });
        Wire.Reader destroyed = rest(fire(177, at(1, 2, 3).i32(0).i32(STONE).i32(2).i32(1)));
        assertEquals(STONE, destroyed.i32(), "the state of the particles");
        assertEquals(9, destroyed.i32());
        assertEquals(0, destroyed.i32(), "no drops");
        assertEquals(0, destroyed.i32(), "no effect");
        Wire.Reader broken = rest(fire(178, at(1, 2, 3).i32(1).i32(2).i32(4).i32(0).i32(1).bytes(STONES)));
        assertEquals(4, broken.i32());
        assertEquals(0, broken.i32(), "no drops left");
        expect("destroy AIR 2 true", "break by 1 2 4 3");
    }

    private void cauldronsAndComposters() throws Exception {
        on(CauldronLevelChangeEvent.class, e -> {
            seen.add("cauldron " + e.getReason() + " " + e.getNewState().getType() + " " + e.getEntity().getName());
            e.setCancelled(e.getReason() == CauldronLevelChangeEvent.ChangeReason.BUCKET_FILL);
        });
        on(CompostItemEvent.class, e -> {
            seen.add("compost " + e.getItem().getType() + " " + e.getLevelsToRaise());
            e.setLevelsToRaise(2);
        });
        on(EntityCompostItemEvent.class, e -> {
            seen.add("by " + e.getEntity().getName());
            e.setCancelled(true);
        });
        byte[] filled = fire(179, at(1, 2, 3).i32(STONE).i32(STEVE).text("BOTTLE_EMPTY"));
        assertEquals(STONE, rest(filled).i32());
        assertEquals(1, fire(179, at(1, 2, 3).i32(0).i32(STEVE).text("BUCKET_FILL"))[0]);
        assertEquals(2, rest(fire(180, at(1, 2, 3).bytes(STONES).i32(0).i32(-1))).i32());
        assertEquals(1, fire(180, at(1, 2, 3).bytes(STONES).i32(1).i32(STEVE))[0]);
        expect("cauldron BOTTLE_EMPTY STONE Steve", "cauldron BUCKET_FILL AIR Steve", "compost STONE 0",
                "compost STONE 1", "by Steve");
    }

    private void potsLecternsAndHarvests() throws Exception {
        on(PlayerFlowerPotManipulateEvent.class, e -> {
            seen.add("pot " + spot(e.getFlowerpot()) + " " + e.getItem().getType() + " " + e.isPlacing());
            e.setCancelled(e.isPlacing());
        });
        on(PlayerInsertLecternBookEvent.class, e -> {
            seen.add("lectern " + e.getBook().getType());
            e.setBook(new ItemStack(Material.JUKEBOX));
        });
        on(PlayerHarvestBlockEvent.class, e -> {
            seen.add("harvest " + e.getHand() + " " + e.getItemsHarvested().size());
            e.getItemsHarvested().getFirst().setAmount(8);
        });
        on(PlayerShearBlockEvent.class, e -> {
            seen.add("shear " + e.getItem().getType() + " " + e.getHand());
            e.getDrops().add(new ItemStack(Material.STONE, 2));
        });
        assertEquals(1, fire(181, who().bytes(STONES).i32(1))[0]);
        assertEquals(0, fire(181, who().bytes(STONES).i32(0))[0]);
        Wire.Reader book = rest(fire(182, who().bytes(GOLD)));
        assertEquals(Material.JUKEBOX, ItemCodec.decode(book.bytes()).getType());
        Wire.Reader berries = rest(fire(183, who().i32(1).i32(1).bytes(STONES)));
        assertEquals(1, berries.i32());
        assertEquals(8, amount(berries));
        Wire.Reader comb = rest(fire(184, who().bytes(STONES).i32(0).i32(1).bytes(STONES)));
        assertEquals(2, comb.i32());
        expect("pot 1 2 3 STONE true", "pot 1 2 3 STONE false", "lectern GOLD_BLOCK", "harvest OFF_HAND 1",
                "shear STONE HAND");
    }

    // A world, a player and a block.
    private static Wire.Writer who() {
        return new Wire.Writer().i32(0).i32(STEVE).i32(1).i32(2).i32(3);
    }

    private void dispensersAndLoot() throws Exception {
        on(BlockPreDispenseEvent.class, e -> {
            seen.add("slot " + e.getSlot() + " " + e.getItemStack().getAmount());
            e.setCancelled(true);
        });
        on(BlockFailedDispenseEvent.class, e -> e.shouldPlayEffect(false));
        on(BlockDispenseLootEvent.class, e -> {
            seen.add("loot " + e.getLootTable().getKey() + " " + e.getPlayer().getName());
            e.setDispensedLoot(List.of(new ItemStack(Material.STONE, 5)));
        });
        on(SculkBloomEvent.class, e -> e.setCharge(e.getCharge() * 2));
        assertEquals(1, fire(186, at(1, 2, 3).bytes(STONES).i32(4))[0]);
        assertEquals(0, rest(fire(187, at(1, 2, 3))).i32(), "no click");
        Wire.Reader vault = rest(fire(188, at(1, 2, 3).i32(STEVE).text("minecraft:chests/a").i32(1).bytes(STONES)));
        assertEquals(1, vault.i32());
        assertEquals(5, amount(vault));
        assertEquals(14, rest(fire(189, at(1, 2, 3).i32(7))).i32());
        expect("slot 4 3", "loot minecraft:chests/a Steve");
    }

    private void diggingWithoutBreaking() throws Exception {
        on(BlockDamageAbortEvent.class, e -> seen.add("abort " + e.getPlayer().getName() + " "
                + e.getItemInHand().getType()));
        on(BlockBreakProgressUpdateEvent.class, e -> seen.add("progress " + e.getProgress() + " "
                + e.getEntity().getName()));
        fire(195, who().bytes(STONES));
        fire(196, who().i64(Double.doubleToLongBits(0.5)));
        expect("abort Steve STONE", "progress 0.5 Steve");
    }

    private void fluidsNameTheirDirection() throws Exception {
        on(BlockFromToEvent.class, e -> {
            seen.add(e.getFace() + " " + spot(e.getToBlock()));
            e.setCancelled(e.getFace() == BlockFace.DOWN);
        });
        assertEquals(1, fire(44, at(1, 70, 3).i32(1).i32(69).i32(3))[0]);
        assertEquals(0, fire(44, at(1, 70, 3).i32(2).i32(70).i32(3)).length);
        assertEquals(0, fire(44, at(1, 70, 3).i32(8).i32(72).i32(9)).length);
        expect("DOWN 1 69 3", "EAST 2 70 3", "SELF 8 72 9");
    }
}
