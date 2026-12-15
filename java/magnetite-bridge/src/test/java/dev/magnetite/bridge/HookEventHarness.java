package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.event.player.PlayerArmorChangeEvent;
import com.destroystokyo.paper.event.player.PlayerClientOptionsChangeEvent;
import com.destroystokyo.paper.event.player.PlayerJumpEvent;
import com.destroystokyo.paper.event.player.PlayerSetSpawnEvent;
import com.destroystokyo.paper.event.player.PlayerUseUnknownEntityEvent;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.connection.PlayerConfigurationConnection;
import io.papermc.paper.event.connection.configuration.AsyncPlayerConnectionConfigureEvent;
import io.papermc.paper.event.entity.EntityEquipmentChangedEvent;
import io.papermc.paper.event.player.PlayerClientLoadedWorldEvent;
import io.papermc.paper.event.player.PlayerItemFrameChangeEvent.ItemFrameChangeAction;
import io.papermc.paper.event.player.PlayerItemFrameChangeEvent;
import io.papermc.paper.event.player.PlayerStopUsingItemEvent;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.reflect.Field;
import java.net.URI;
import java.util.Arrays;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import net.kyori.adventure.resource.ResourcePackInfo;
import net.kyori.adventure.resource.ResourcePackRequest;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.bukkit.event.Event;
import org.bukkit.event.EventPriority;
import org.bukkit.event.HandlerList;
import org.bukkit.event.Listener;
import org.bukkit.event.block.BlockFadeEvent;
import org.bukkit.event.block.BlockGrowEvent;
import org.bukkit.event.block.BlockIgniteEvent;
import org.bukkit.event.block.BlockPhysicsEvent;
import org.bukkit.event.block.BlockSpreadEvent;
import org.bukkit.event.block.SpongeAbsorbEvent;
import org.bukkit.event.entity.EntityAirChangeEvent;
import org.bukkit.event.entity.EntityBreakDoorEvent;
import org.bukkit.event.entity.EntityBreedEvent;
import org.bukkit.event.entity.EntityChangeBlockEvent;
import org.bukkit.event.entity.EntityCombustByBlockEvent;
import org.bukkit.event.entity.EntityCombustEvent;
import org.bukkit.event.entity.EntityDamageByEntityEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityDismountEvent;
import org.bukkit.event.entity.EntityMountEvent;
import org.bukkit.event.entity.EntityRegainHealthEvent;
import org.bukkit.event.entity.EntityResurrectEvent;
import org.bukkit.event.entity.EntityTameEvent;
import org.bukkit.event.entity.EntityTeleportEvent;
import org.bukkit.event.entity.EntityTransformEvent;
import org.bukkit.event.entity.ExplosionPrimeEvent;
import org.bukkit.event.entity.ProjectileHitEvent;
import org.bukkit.event.entity.SlimeSplitEvent;
import org.bukkit.event.entity.VillagerAcquireTradeEvent;
import org.bukkit.event.entity.VillagerReplenishTradeEvent;
import org.bukkit.event.inventory.InventoryDragEvent;
import org.bukkit.event.player.PlayerShearEntityEvent;
import org.bukkit.event.player.PlayerSpawnChangeEvent;
import org.bukkit.event.vehicle.VehicleDamageEvent;
import org.bukkit.event.vehicle.VehicleEnterEvent;
import org.bukkit.event.vehicle.VehicleExitEvent;
import org.bukkit.event.weather.WeatherChangeEvent;
import org.bukkit.event.world.EntitiesLoadEvent;
import org.bukkit.event.world.EntitiesUnloadEvent;
import org.bukkit.event.world.TimeSkipEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;

/** Payloads of the world hook events as Rust builds them, read by real listeners. */
@SuppressWarnings({"deprecation", "removal"})
final class HookEventHarness {

    /** Runs a task on the harness Server thread. */
    interface OnServer {
        Object run(Callable<Object> task) throws Exception;
    }

    private static final int STONE = 1;
    private static final int GRASS = 3;
    private static final int GOLD = 5;
    private static final int STEVE = 7;

    private final OnServer server;
    private final Plugin plugin;
    private final Listener owner = new Listener() { };
    private final List<String> seen = new CopyOnWriteArrayList<>();

    private HookEventHarness(OnServer server, Plugin plugin) {
        this.server = server;
        this.plugin = plugin;
    }

    static void run(OnServer server) throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("AdapterBase");
        assertNotNull(plugin);
        HookEventHarness h = new HookEventHarness(server, plugin);
        try {
            h.blockChanges();
            h.igniteAndPhysics();
            h.spongeList();
            h.entityAmounts();
            h.weatherAndBatch();
            h.movesAndClocks();
            h.lifeEvents();
            h.hitsAndDoors();
            h.ridesAndFrames();
            h.drags();
            h.jumpsAndGear();
            h.shearsAndSpawns();
            withHostCalls(h::configuration);
        } finally {
            server.run(() -> {
                HandlerList.unregisterAll(h.owner);
                return null;
            });
        }
    }

    private <E extends Event> void on(Class<E> type, Consumer<E> body) throws Exception {
        server.run(() -> {
            Bukkit.getPluginManager().registerEvent(type, owner, EventPriority.NORMAL, (l, event) -> {
                if (type.isInstance(event)) {
                    body.accept(type.cast(event));
                }
            }, plugin);
            return null;
        });
    }

    // A ride fires the vehicle event and the entity event, and frames and chunks name what changes.
    private void ridesAndFrames() throws Exception {
        on(VehicleEnterEvent.class, e -> seen.add("enter " + e.getVehicle().getType()));
        on(VehicleExitEvent.class, e -> seen.add("exit " + e.isCancellable()));
        on(EntityMountEvent.class, e -> {
            seen.add("mount " + e.getMount().getType());
            e.setCancelled(e.getMount().getType() == EntityType.ZOMBIE);
        });
        on(EntityDismountEvent.class, e -> seen.add("dismount " + e.getDismounted().getType()));
        on(PlayerItemFrameChangeEvent.class, e -> {
            seen.add(e.getAction() + " " + e.getItemStack().getType());
            e.setCancelled(e.getAction() == ItemFrameChangeAction.REMOVE);
            e.setItemStack(new ItemStack(Material.GOLD_BLOCK));
        });
        on(EntitiesLoadEvent.class, e -> seen.add("load " + e.getChunk().getX() + " " + e.getEntities().size()));
        on(EntitiesUnloadEvent.class, e -> seen.add("unload " + e.getChunk().getZ()));
        fire(132, zombie(mob(new Wire.Writer().i32(0).i32(2), "minecraft:oak_boat")));
        byte[] refused = fire(132, zombie(zombie(new Wire.Writer().i32(0).i32(2))));
        assertEquals(1, refused[0] & 1, "entities that are no vehicle can be mounted too");
        fire(132, zombie(mob(new Wire.Writer().i32(0).i32(3), "minecraft:oak_boat")).i32(1));
        byte[] stone = ItemCodec.encode(new ItemStack(Material.STONE));
        byte[] placed = fire(150, mob(new Wire.Writer().i32(0), "minecraft:item_frame").i32(STEVE).i32(0).bytes(stone));
        assertEquals(2, placed[0]);
        assertEquals(Material.GOLD_BLOCK, ItemCodec.decode(result(placed).bytes()).getType());
        byte[] kept = fire(150, mob(new Wire.Writer().i32(0), "minecraft:item_frame").i32(STEVE).i32(1).bytes(stone));
        assertEquals(1, kept[0]);
        fire(151, new Wire.Writer().i32(0).i32(2).i32(3).i32(1).i32(1).i32(STEVE));
        fire(151, new Wire.Writer().i32(0).i32(2).i32(3).i32(0).i32(0));
        assertEquals(List.of("enter OAK_BOAT", "mount OAK_BOAT", "mount ZOMBIE", "exit true", "dismount OAK_BOAT",
                "PLACE STONE", "REMOVE STONE", "load 2 1", "unload 3"), seen);
        seen.clear();
    }

    private static Wire.Writer spot(Wire.Writer w, double x, double y, double z) {
        return w.i64(Double.doubleToLongBits(x)).i64(Double.doubleToLongBits(y)).i64(Double.doubleToLongBits(z))
                .i64(0).i64(0);
    }

    // A refused jump answers the changed place, gear changes name their slots and a plugin can stand in for a totem.
    private void jumpsAndGear() throws Exception {
        on(PlayerJumpEvent.class, e -> {
            seen.add("jump " + e.getFrom().getY() + " " + e.getTo().getY());
            e.setFrom(e.getFrom().add(1, 0, 0));
            e.setCancelled(true);
        });
        on(PlayerArmorChangeEvent.class, e -> seen.add("armor " + e.getSlot() + " " + e.getNewItem().getType()));
        on(EntityEquipmentChangedEvent.class, e -> seen.add("gear " + e.getEquipmentChanges().keySet()));
        on(EntityResurrectEvent.class, e -> {
            seen.add("totem " + e.getHand() + " " + e.isCancelled());
            e.setCancelled(false);
        });
        Wire.Reader back = result(fire(155, spot(spot(new Wire.Writer().i32(0).i32(STEVE), 2, 64, 2), 2, 64.5, 2)));
        assertEquals(3.0, Double.longBitsToDouble(back.i64()));
        byte[] stone = ItemCodec.encode(new ItemStack(Material.STONE));
        byte[] none = new byte[0];
        Wire.Writer steve = new Wire.Writer().i32(0).i32(STEVE).text("minecraft:player").i64(0).i64(0).i64(0);
        fire(156, steve.i32(2).i32(0).bytes(none).bytes(stone)
                .i32(5).bytes(none).bytes(stone));
        fire(156, zombie(new Wire.Writer().i32(0)).i32(1).i32(1).bytes(stone).bytes(none));
        assertEquals(0, fire(157, zombie(new Wire.Writer().i32(0)).i32(-1))[0]);
        assertEquals(List.of("jump 64.0 64.5", "armor HEAD STONE", "gear [HAND, HEAD]", "gear [OFF_HAND]",
                "totem null true"), seen);
        seen.clear();
    }

    private void shearsAndSpawns() throws Exception {
        on(PlayerShearEntityEvent.class, e -> {
            seen.add("shear " + e.getDrops().size());
            e.setDrops(List.of(new ItemStack(Material.GOLD_BLOCK), new ItemStack(Material.STONE)));
        });
        on(PlayerSpawnChangeEvent.class, e -> {
            seen.add("old " + e.getCause());
            e.setForced(true);
        });
        on(PlayerSetSpawnEvent.class, e -> {
            seen.add("new " + e.getCause() + " " + e.isForced());
            e.setNotification(Component.text("moved"));
        });
        on(PlayerStopUsingItemEvent.class, e -> seen.add("stop " + e.getTicksHeldFor()));
        byte[] stone = ItemCodec.encode(new ItemStack(Material.STONE));
        Wire.Reader drops = result(fire(158, zombie(new Wire.Writer().i32(0).i32(STEVE)).bytes(stone).i32(0)
                .i32(1).bytes(stone)));
        assertEquals(2, drops.i32());
        assertEquals(Material.GOLD_BLOCK, ItemCodec.decode(drops.bytes()).getType());
        Wire.Reader spawn = result(fire(159, spot(new Wire.Writer().i32(0).i32(STEVE).text("BED").i32(1).i32(0), 4, 70, 5)
                .i32(0).i32(1)));
        assertEquals(1, spawn.i32());
        assertEquals(0, spawn.i32());
        assertEquals(4.0, Double.longBitsToDouble(spawn.i64()));
        spawn.i64();
        spawn.i64();
        spawn.i64();
        assertEquals(1, spawn.i32());
        assertTrue(spawn.text().contains("moved"));
        fire(160, new Wire.Writer().i32(0).i32(STEVE).bytes(stone).i32(12));
        assertEquals(List.of("shear 1", "old BED", "new BED true", "stop 12"), seen);
        seen.clear();
    }

    // Slots 9 and 10 take three stones each and one stays on the cursor.
    private Wire.Writer drag() {
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(0).i32(0).i32(0).i32(0);
        w.bytes(ItemCodec.encode(new ItemStack(Material.STONE, 7))).bytes(ItemCodec.encode(new ItemStack(Material.STONE)));
        byte[] three = ItemCodec.encode(new ItemStack(Material.STONE, 3));
        return w.i32(2).i32(9).bytes(three).i32(10).bytes(three);
    }

    private void drags() throws Exception {
        boolean[] cancel = {false};
        on(InventoryDragEvent.class, e -> {
            seen.add(e.getType() + " " + e.getOldCursor().getAmount() + " " + e.getRawSlots() + " "
                    + e.getNewItems().get(9).getAmount());
            e.setCursor(new ItemStack(Material.GOLD_BLOCK));
            e.setCancelled(cancel[0]);
        });
        byte[] changed = fire(152, drag());
        assertEquals(2, changed[0]);
        assertEquals(Material.GOLD_BLOCK, ItemCodec.decode(result(changed).bytes()).getType());
        cancel[0] = true;
        assertEquals(1, fire(152, drag())[0]);
        assertEquals(List.of("EVEN 7 [9, 10] 3", "EVEN 7 [9, 10] 3"), seen);
        seen.clear();
    }

    // Runs a check with the host calls the harness table leaves out.
    private static void withHostCalls(Callable<Void> check) throws Exception {
        Field current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        Object previous = current.get(null);
        current.set(null, MenuViewHarness.withHostCall((NativeTable) previous));
        try {
            check.call();
        } finally {
            current.set(null, previous);
        }
    }

    // A listener offers a pack and asks for a cookie, and the answers reach it until the phase ends.
    private Void configuration() throws Exception {
        UUID pack = new UUID(1, 2);
        List<PlayerConfigurationConnection> held = new CopyOnWriteArrayList<>();
        List<CompletableFuture<byte[]>> cookies = new CopyOnWriteArrayList<>();
        on(AsyncPlayerConnectionConfigureEvent.class, e -> {
            PlayerConfigurationConnection c = e.getConnection();
            held.add(c);
            seen.add(c.getProfile().getName() + " " + c.getClientAddress().getPort() + " "
                    + c.getVirtualHost().getHostString() + " " + c.getClientOption(ClientOption.VIEW_DISTANCE));
            c.getAudience().sendResourcePacks(ResourcePackRequest.resourcePackRequest()
                    .packs(ResourcePackInfo.resourcePackInfo(pack, URI.create("https://example.com/a.zip"), "ab"))
                    .callback((id, status, audience) -> seen.add(id.equals(pack) + " " + status)));
            cookies.add(c.retrieveCookie(new NamespacedKey("shop", "id")));
            cookies.add(c.retrieveCookie(new NamespacedKey("shop", "late")));
        });
        Wire.Writer joining = new Wire.Writer().i32(40).text("Alex").i64(3).i64(4).i32(0);
        joining.i32(1).text("127.0.0.1").i32(5000).i32(0).text("play.example.com:25565").i32(0).text("vanilla");
        joining.text("en_us").i32(12).i32(0).i32(1).i32(127).i32(1).i32(0).i32(1).i32(0);
        fireAsync(153, joining);
        fireAsync(154, new Wire.Writer().i32(40).i32(0).i64(1).i64(2).i32(3));
        fireAsync(154, new Wire.Writer().i32(40).i32(0).i64(1).i64(2).i32(0));
        fireAsync(154, new Wire.Writer().i32(40).i32(1).text("shop:id").i32(1).bytes(new byte[] {5}));
        assertEquals(List.of("Alex 5000 play.example.com 12", "true ACCEPTED", "true SUCCESSFULLY_LOADED"), seen);
        assertArrayEquals(new byte[] {5}, cookies.get(0).get(5, TimeUnit.SECONDS));
        assertTrue(held.get(0).isConnected());
        fireAsync(154, new Wire.Writer().i32(40).i32(2));
        assertFalse(held.get(0).isConnected());
        assertTrue(cookies.get(1).isCompletedExceptionally(), "nothing answers a connection that ended");
        seen.clear();
        return null;
    }

    // Fires one event on this thread, as the network workers do.
    private static void fireAsync(int kind, Wire.Writer payload) {
        byte[] bytes = payload.toBytes();
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment in = arena.allocateFrom(JAVA_BYTE, bytes);
            assertTrue(Upcalls.event(kind, in, bytes.length, arena.allocate(256), 256) >= 0);
        }
    }

    // Fires one event through the upcall body and returns the result bytes.
    private byte[] fire(int kind, Wire.Writer payload) throws Exception {
        byte[] bytes = payload.toBytes();
        try (Arena arena = Arena.ofShared()) {
            MemorySegment out = arena.allocate(256);
            MemorySegment in = arena.allocateFrom(JAVA_BYTE, bytes);
            int n = (Integer) server.run(() -> Upcalls.event(kind, in, bytes.length, out, 256));
            return n <= 0 ? new byte[0] : out.asSlice(0, n).toArray(JAVA_BYTE);
        }
    }

    private static Wire.Writer at(Wire.Writer w, int x, int y, int z) {
        return w.i32(x).i32(y).i32(z);
    }

    private static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    private static Wire.Writer zombie(Wire.Writer w) {
        return mob(w, "minecraft:zombie");
    }

    private static Wire.Writer mob(Wire.Writer w, String type) {
        return dbl(dbl(dbl(w.i32(-1).text(type), 0.5), 64), 0.5);
    }

    private static Wire.Writer recipe(Wire.Writer w, int maxUses) {
        byte[] stone = ItemCodec.encode(new ItemStack(Material.STONE));
        w.bytes(stone).i32(1).bytes(stone).i32(0).i32(maxUses).i32(1).i32(2);
        return dbl(w, 0.05).i32(0).i32(0);
    }

    private static String spot(Block b) {
        return b.getX() + " " + b.getY() + " " + b.getZ();
    }

    private static Wire.Reader result(byte[] bytes) {
        return new Wire.Reader(Arrays.copyOfRange(bytes, 1, bytes.length));
    }

    // Grow and fade carry the new state, which listeners may change, and a spread names its source.
    private void blockChanges() throws Exception {
        on(BlockGrowEvent.class, e -> {
            seen.add("grow " + e.getNewState().getType());
            if (e.getBlock().getX() == 2) {
                e.setCancelled(true);
            } else {
                e.getNewState().setBlockData(e.getBlock().getRelative(BlockFace.DOWN).getBlockData());
            }
        });
        on(BlockSpreadEvent.class, e -> seen.add("spread " + spot(e.getBlock()) + " from " + spot(e.getSource())
                + " " + e.getNewState().getType()));
        on(BlockFadeEvent.class, e -> {
            seen.add("fade " + e.getNewState().getType());
            e.getNewState().setBlockData(e.getBlock().getRelative(BlockFace.DOWN).getBlockData());
        });
        byte[] grown = fire(102, at(new Wire.Writer().i32(0), 1, 64, 1).i32(GOLD));
        assertEquals(0, grown[0]);
        assertEquals(GRASS, result(grown).i32(), "a changed new state comes back");
        byte[] stopped = fire(102, at(new Wire.Writer().i32(0), 2, 64, 1).i32(GOLD));
        assertEquals(1, stopped[0] & 1);
        fire(100, at(at(new Wire.Writer().i32(0), 3, 64, 3).i32(GOLD), 3, 63, 3));
        byte[] faded = fire(103, at(new Wire.Writer().i32(0), 4, 64, 4).i32(0));
        assertEquals(GRASS, result(faded).i32());
        assertEquals(List.of("grow GOLD_BLOCK", "grow GOLD_BLOCK", "spread 3 64 3 from 3 63 3 GOLD_BLOCK",
                "fade AIR"), seen);
        seen.clear();
    }

    // Ignite with a source block and no entity, and a neighbour update naming the changed block.
    private void igniteAndPhysics() throws Exception {
        on(BlockIgniteEvent.class, e -> {
            Block from = e.getIgnitingBlock();
            seen.add("ignite " + e.getCause() + " " + spot(e.getBlock()) + " from " + (from == null ? "-" : spot(from))
                    + " by " + e.getIgnitingEntity());
            e.setCancelled(true);
        });
        on(BlockPhysicsEvent.class, e -> {
            seen.add("physics " + spot(e.getBlock()) + " " + e.getChangedType() + " from " + spot(e.getSourceBlock()));
            e.setCancelled(e.getBlock().getY() == 70);
        });
        byte[] ignite = fire(104, at(at(new Wire.Writer().i32(0), 5, 64, 5).i32(2).i32(1), 5, 64, 6)
                .i32(-1).text("").i64(0).i64(0).i64(0));
        assertEquals(1, ignite[0] & 1);
        byte[] kept = fire(105, at(at(new Wire.Writer().i32(0), 6, 71, 6).i32(STONE), 6, 72, 6));
        assertEquals(0, kept.length == 0 ? 0 : kept[0] & 1);
        byte[] cut = fire(105, at(at(new Wire.Writer().i32(0), 6, 70, 6).i32(STONE), 6, 70, 6));
        assertEquals(1, cut[0] & 1);
        assertEquals(List.of("ignite SPREAD 5 64 5 from 5 64 6 by null", "physics 6 71 6 STONE from 6 72 6",
                "physics 6 70 6 STONE from 6 70 6"), seen);
        seen.clear();
    }

    // A sponge listener may drop blocks from the list, and only the kept ones come back.
    private void spongeList() throws Exception {
        on(SpongeAbsorbEvent.class, e -> {
            seen.add("sponge " + spot(e.getBlock()) + " " + e.getBlocks().size());
            e.getBlocks().removeIf(s -> s.getX() == 8);
        });
        Wire.Writer w = at(new Wire.Writer().i32(0), 7, 64, 7).i32(2);
        at(w, 8, 64, 7).i32(0);
        at(w, 7, 64, 8).i32(0);
        Wire.Reader r = result(fire(110, w));
        assertEquals(1, r.i32());
        assertEquals(List.of(7, 64, 8, 0), List.of(r.i32(), r.i32(), r.i32(), r.i32()));
        assertEquals(List.of("sponge 7 64 7 2"), seen);
        seen.clear();
    }

    // Amounts a listener changes come back as doubles.
    private void entityAmounts() throws Exception {
        on(EntityRegainHealthEvent.class, e -> {
            seen.add("regain " + e.getRegainReason() + " " + e.getAmount() + " " + e.isFastRegen());
            e.setAmount(e.getAmount() * 2);
        });
        on(EntityCombustEvent.class, e -> {
            String by = e instanceof EntityCombustByBlockEvent b && b.getCombuster() != null ? spot(b.getCombuster())
                    : "-";
            seen.add("combust " + e.getEntity().getType() + " by " + by);
            e.setDuration(3.0f);
        });
        byte[] regain = fire(115, dbl(zombie(new Wire.Writer().i32(0)), 2).text("MAGIC_REGEN").i32(0));
        assertEquals(4.0, Double.longBitsToDouble(result(regain).i64()));
        byte[] burn = fire(120, at(dbl(zombie(new Wire.Writer().i32(0)), 8).i32(1), 9, 63, 9));
        assertEquals(3.0, Double.longBitsToDouble(result(burn).i64()));
        assertEquals(List.of("regain MAGIC_REGEN 2.0 false", "combust ZOMBIE by 9 63 9"), seen);
        seen.clear();
    }

    // A redirected teleport, a changed vehicle damage and a shorter time skip come back.
    private void movesAndClocks() throws Exception {
        on(EntityTeleportEvent.class, e -> {
            seen.add("teleport " + e.getTo().getY());
            e.setTo(e.getTo().clone().add(0, 5, 0));
        });
        on(VehicleDamageEvent.class, e -> {
            seen.add("vehicle " + e.getVehicle().getType() + " " + e.getDamage() + " by " + e.getAttacker());
            e.setDamage(1.5);
        });
        on(TimeSkipEvent.class, e -> {
            seen.add("skip " + e.getSkipReason() + " " + e.getSkipAmount());
            e.setSkipAmount(100);
        });
        Wire.Writer tp = zombie(new Wire.Writer().i32(0));
        for (double v : new double[] {0.5, 64, 0.5, 0, 0, 8.5, 70, 8.5, 90, 0}) {
            dbl(tp, v);
        }
        byte[] moved = fire(119, tp);
        assertEquals(2, moved[0]);
        Wire.Reader to = result(moved);
        assertEquals(List.of(8.5, 75.0, 8.5), List.of(Double.longBitsToDouble(to.i64()),
                Double.longBitsToDouble(to.i64()), Double.longBitsToDouble(to.i64())));
        Wire.Writer hit = dbl(dbl(dbl(new Wire.Writer().i32(0).i32(4).i32(-1).text("minecraft:oak_boat"), 1.5), 64),
                1.5);
        dbl(hit.i32(-1).text("").i64(0).i64(0).i64(0).text("minecraft:generic"), 4);
        assertEquals(1.5, Double.longBitsToDouble(result(fire(132, hit)).i64()));
        byte[] skip = fire(136, new Wire.Writer().i32(0).i32(3).text("COMMAND").i64(1000));
        assertEquals(100, result(skip).i64());
        assertEquals(List.of("teleport 70.0", "vehicle OAK_BOAT 4.0 by null", "skip COMMAND 1000"), seen);
        seen.clear();
    }

    /** Hook answers for breeding, taming, explosives and trades, each reporting what changed. */
    private void lifeEvents() throws Exception {
        on(EntityBreedEvent.class, e -> {
            seen.add("breed " + e.getEntity().getType() + " " + e.getMother().getType() + " " + e.getExperience());
            e.setExperience(2);
        });
        on(EntityTameEvent.class, e -> {
            seen.add("tame " + e.getEntity().getType() + " " + e.getOwner().getName());
            e.setCancelled(true);
        });
        on(ExplosionPrimeEvent.class, e -> {
            seen.add("prime " + e.getEntity().getType() + " " + e.getRadius() + " " + e.getFire());
            e.setRadius(6.5f);
            e.setFire(true);
        });
        on(EntityAirChangeEvent.class, e -> {
            seen.add("air " + e.getAmount());
            e.setAmount(100);
        });
        on(VillagerAcquireTradeEvent.class, e -> {
            seen.add("acquire " + e.getRecipe().getResult().getType() + " " + e.getRecipe().getMaxUses());
            e.getRecipe().setMaxUses(3);
        });
        on(VillagerReplenishTradeEvent.class, e -> {
            seen.add("replenish " + e.getRecipe().getMaxUses());
            e.setCancelled(true);
        });
        on(SlimeSplitEvent.class, e -> {
            seen.add("split " + e.getEntity().getType() + " " + e.getCount());
            e.setCount(1);
        });
        on(EntityTransformEvent.class, e -> {
            seen.add("transform " + e.getTransformReason() + " " + e.getTransformedEntity().getType());
            e.setCancelled(true);
        });
        on(EntityChangeBlockEvent.class, e -> {
            seen.add("change " + e.isCancelled());
            e.setCancelled(false);
        });
        on(PlayerClientOptionsChangeEvent.class, e -> seen.add("options " + e.getLocale() + " " + e.getViewDistance()
                + " " + e.getMainHand() + " " + e.getChatVisibility() + " " + e.getSkinParts().hasHatsEnabled() + " "
                + e.getParticleVisibility()));
        on(PlayerUseUnknownEntityEvent.class, e -> seen.add("unknown " + e.getEntityId() + " " + e.isAttack() + " "
                + e.getHand() + " " + e.getClickedRelativePosition()));
        on(PlayerClientLoadedWorldEvent.class, e -> seen.add("loaded " + e.getPlayer().getName() + " " + e.isTimeout()));

        Wire.Writer breed = mob(mob(mob(new Wire.Writer().i32(0).i32(0), "minecraft:cow"), "minecraft:cow"),
                "minecraft:cow");
        Wire.Reader bred = result(fire(123, breed.i32(-1).i32(0).i32(5)));
        assertEquals(2, bred.i32(), "the experience a listener set");
        byte[] tamed = fire(123, mob(new Wire.Writer().i32(0).i32(1), "minecraft:wolf").i32(STEVE));
        assertEquals(1, tamed[0] & 1, "a cancelled tame");

        byte[] primed = fire(127, dbl(mob(new Wire.Writer().i32(0), "minecraft:creeper"), 3).i32(0));
        Wire.Reader blast = result(primed);
        assertEquals(6.5, Double.longBitsToDouble(blast.i64()));
        assertEquals(1, blast.i32(), "the fire a listener set");
        assertEquals(100, result(fire(129, zombie(new Wire.Writer().i32(0)).i32(299))).i32());

        Wire.Reader acquired = result(fire(130, recipe(mob(new Wire.Writer().i32(0).i32(0), "minecraft:villager"),
                12)));
        acquired.bytes();
        assertEquals(1, acquired.i32(), "one ingredient");
        acquired.bytes();
        assertEquals(0, acquired.i32());
        assertEquals(3, acquired.i32(), "the max uses a listener set");
        byte[] kept = fire(130, recipe(mob(new Wire.Writer().i32(0).i32(1), "minecraft:villager"), 12));
        assertEquals(1, kept[0] & 1, "a cancelled restock");

        assertEquals(1, result(fire(131, mob(new Wire.Writer().i32(0).i32(1), "minecraft:slime").i32(3))).i32());
        Wire.Writer drowned = zombie(new Wire.Writer().i32(0).i32(0)).text("DROWNED").i32(1);
        assertEquals(1, fire(131, mob(drowned, "minecraft:drowned"))[0] & 1, "a cancelled transform");

        byte[] grazed = fire(114, at(zombie(new Wire.Writer().i32(0)), 1, 64, 1).i32(STONE).i32(1));
        assertEquals(0, grazed[0] & 1, "a listener lets a cancelled change happen");

        Wire.Writer tp = zombie(new Wire.Writer().i32(0));
        for (double v : new double[] {0.5, 64, 0.5, 0, 0, 8.5, 70, 8.5, 90, 0}) {
            dbl(tp, v);
        }
        byte[] across = fire(119, tp.i32(0).i32(1));
        assertEquals(2, across[0]);
        Wire.Reader to = result(across);
        for (int i = 0; i < 5; i++) {
            to.i64();
        }
        assertEquals(1, to.i32(), "the world it goes to");

        byte[] options = fire(140, new Wire.Writer().i32(STEVE).text("en_gb").i32(10).i32(1).i32(1).i32(0x7F).i32(0)
                .i32(0).i32(1).i32(2));
        assertEquals(0, options.length, "the options event answers nothing");
        fire(148, dbl(dbl(dbl(new Wire.Writer().i32(STEVE).i32(9000).i32(1).i32(1), 0.5), 1), 0));
        fire(148, dbl(dbl(dbl(new Wire.Writer().i32(STEVE).i32(9000).i32(0).i32(0), 0), 0), 0));
        fire(149, new Wire.Writer().i32(STEVE).i32(1));

        assertEquals(List.of("breed COW COW 5", "tame WOLF Steve", "prime CREEPER 3.0 false", "air 299",
                "acquire STONE 12", "replenish 12", "split SLIME 3", "transform DROWNED DROWNED", "change true",
                "teleport 70.0", "options en_gb 10 LEFT SYSTEM true MINIMAL",
                "unknown 9000 false OFF_HAND 0.5,1.0,0.0", "unknown 9000 true HAND null", "loaded Steve true"), seen);
        seen.clear();
    }

    private static Wire.Writer known(Wire.Writer w, int id, String type) {
        return dbl(dbl(dbl(w.i32(id).text(type), 0.5), 64), 0.5);
    }

    // The rest of a hit source without an event damager, a cause, a block or a place.
    private static Wire.Writer plain(Wire.Writer w) {
        return known(w, -1, "").text("").i32(0).i32(0).i32(0);
    }

    // A hit names the entity that dealt it and who is behind it, and a broken door is its own event.
    private void hitsAndDoors() throws Exception {
        on(EntityDamageEvent.class, e -> {
            DamageSource s = e.getDamageSource();
            String by = e instanceof EntityDamageByEntityEvent b ? b.getDamager().getType().toString() : "-";
            seen.add("hurt " + e.getCause() + " by " + by + " behind "
                    + (s.getCausingEntity() == null ? "-" : s.getCausingEntity().getType()) + " " + s.isIndirect());
            e.setDamage(3);
        });
        on(EntityChangeBlockEvent.class, e -> {
            if (e instanceof EntityBreakDoorEvent door) {
                seen.add("door " + door.getEntity().getType() + " " + door.getTo());
                e.setCancelled(true);
            }
        });
        on(ProjectileHitEvent.class, e -> {
            Player by = (Player) e.getEntity().getShooter();
            seen.add("shot " + e.getEntity().getType() + " by " + (by == null ? "-" : by.getName()));
        });
        fire(118, known(new Wire.Writer().i32(0), 904, "minecraft:snowball").i32(-1).i32(0).i32(STEVE));
        Wire.Writer shot = known(known(new Wire.Writer().i32(STEVE), 900, "minecraft:skeleton"), 901,
                "minecraft:arrow").text("minecraft:arrow");
        plain(shot);
        assertEquals(3.0, Double.longBitsToDouble(result(fire(20, dbl(shot, 4))).i64()));
        Wire.Writer bite = known(known(new Wire.Writer().i32(STEVE), 902, "minecraft:zombie"), 902,
                "minecraft:zombie").text("minecraft:mob_attack");
        fire(20, dbl(plain(bite), 4));
        assertTrue(Bukkit.getPlayer("Steve").getLastDamageCause() instanceof EntityDamageByEntityEvent);
        Wire.Writer blast = known(known(new Wire.Writer().i32(STEVE), -1, ""), 903, "minecraft:creeper")
                .text("minecraft:explosion");
        fire(20, dbl(plain(blast), 4));
        Wire.Writer bed = known(known(new Wire.Writer().i32(STEVE), -1, ""), -1, "")
                .text("minecraft:bad_respawn_point");
        known(bed, -1, "").text("").i32(1).i32(0).i32(1).i32(64).i32(1).i32(1);
        fire(20, dbl(dbl(dbl(dbl(bed, 1.5), 64.5), 1.5), 4));
        byte[] door = fire(114, at(zombie(new Wire.Writer().i32(0)), 1, 64, 1).i32(0).i32(0).i32(1));
        assertEquals(1, door[0] & 1, "a cancelled door");
        assertEquals(List.of("shot SNOWBALL by Steve", "hurt PROJECTILE by ARROW behind SKELETON true",
                "hurt ENTITY_ATTACK by ZOMBIE behind ZOMBIE false", "hurt ENTITY_EXPLOSION by CREEPER behind - true",
                "hurt BLOCK_EXPLOSION by - behind - false", "change false", "door ZOMBIE AIR"), seen);
        seen.clear();
    }

    // A weather change cancels directly, and records in a batch reach their listeners in order.
    private void weatherAndBatch() throws Exception {
        on(WeatherChangeEvent.class, e -> {
            seen.add("weather " + e.toWeatherState() + " " + e.getCause());
            e.setCancelled(true);
        });
        byte[] weather = fire(135, new Wire.Writer().i32(0).i32(0).i32(1).text("COMMAND"));
        assertEquals(1, weather[0] & 1);
        byte[] physics = at(at(new Wire.Writer().i32(0), 6, 73, 6).i32(STONE), 6, 74, 6).toBytes();
        byte[] rain = new Wire.Writer().i32(0).i32(0).i32(0).text("NATURAL").toBytes();
        Wire.Writer batch = new Wire.Writer().i32(3).i32(105).bytes(physics).i32(250).bytes(rain).i32(135).bytes(rain);
        assertEquals(0, fire(139, batch).length, "a batch answers nothing");
        assertEquals(List.of("weather true COMMAND", "physics 6 73 6 STONE from 6 74 6", "weather false NATURAL"),
                seen);
        assertTrue(seen.stream().noneMatch(s -> s.contains("250")), "unknown kinds are skipped");
        seen.clear();
    }
}
