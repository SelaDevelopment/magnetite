package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.event.entity.EntityAddToWorldEvent;
import com.destroystokyo.paper.event.entity.EntityRemoveFromWorldEvent;
import com.destroystokyo.paper.event.player.PlayerArmorChangeEvent;
import com.destroystokyo.paper.event.player.PlayerClientOptionsChangeEvent;
import com.destroystokyo.paper.event.player.PlayerJumpEvent;
import com.destroystokyo.paper.event.player.PlayerPostRespawnEvent;
import com.destroystokyo.paper.event.player.PlayerSetSpawnEvent;
import com.destroystokyo.paper.event.player.PlayerUseUnknownEntityEvent;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.connection.PlayerConfigurationConnection;
import io.papermc.paper.connection.PlayerConnection;
import io.papermc.paper.event.connection.configuration.AsyncPlayerConnectionConfigureEvent;
import io.papermc.paper.event.entity.EntityDyeEvent;
import io.papermc.paper.event.entity.EntityEquipmentChangedEvent;
import io.papermc.paper.event.entity.EntityKnockbackEvent;
import io.papermc.paper.event.player.PlayerClientLoadedWorldEvent;
import io.papermc.paper.event.player.PlayerCustomClickEvent;
import io.papermc.paper.event.player.PlayerItemFrameChangeEvent.ItemFrameChangeAction;
import io.papermc.paper.event.player.PlayerItemFrameChangeEvent;
import io.papermc.paper.event.player.PlayerItemGroupCooldownEvent;
import io.papermc.paper.event.player.PlayerPickItemEvent;
import io.papermc.paper.event.player.PlayerStopUsingItemEvent;
import io.papermc.paper.event.player.PrePlayerAttackEntityEvent;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.reflect.Field;
import java.net.URI;
import java.util.Arrays;
import java.util.List;
import java.util.Set;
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
import org.bukkit.DyeColor;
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
import org.bukkit.event.block.BlockBreakEvent;
import org.bukkit.event.block.BlockDropItemEvent;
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
import org.bukkit.event.entity.EntityPickupItemEvent;
import org.bukkit.event.entity.EntityRegainHealthEvent;
import org.bukkit.event.entity.EntityResurrectEvent;
import org.bukkit.event.entity.EntityTameEvent;
import org.bukkit.event.entity.EntityTeleportEvent;
import org.bukkit.event.entity.EntityTransformEvent;
import org.bukkit.event.entity.EntityUnleashEvent;
import org.bukkit.event.entity.ExplosionPrimeEvent;
import org.bukkit.event.entity.ItemSpawnEvent;
import org.bukkit.event.entity.PlayerLeashEntityEvent;
import org.bukkit.event.entity.ProjectileHitEvent;
import org.bukkit.event.entity.SlimeSplitEvent;
import org.bukkit.event.entity.VillagerAcquireTradeEvent;
import org.bukkit.event.entity.VillagerReplenishTradeEvent;
import org.bukkit.event.inventory.InventoryDragEvent;
import org.bukkit.event.player.PlayerAttemptPickupItemEvent;
import org.bukkit.event.player.PlayerDropItemEvent;
import org.bukkit.event.player.PlayerInputEvent;
import org.bukkit.event.player.PlayerPickupItemEvent;
import org.bukkit.event.player.PlayerRespawnEvent;
import org.bukkit.event.player.PlayerRiptideEvent;
import org.bukkit.event.player.PlayerShearEntityEvent;
import org.bukkit.event.player.PlayerSpawnChangeEvent;
import org.bukkit.event.vehicle.VehicleDamageEvent;
import org.bukkit.event.vehicle.VehicleEnterEvent;
import org.bukkit.event.vehicle.VehicleExitEvent;
import org.bukkit.event.weather.WeatherChangeEvent;
import org.bukkit.event.world.EntitiesLoadEvent;
import org.bukkit.event.world.EntitiesUnloadEvent;
import org.bukkit.event.world.TimeSkipEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.messaging.Messenger;
import org.bukkit.plugin.messaging.PluginMessageListener;
import org.bukkit.util.Vector;

/** Payloads of the world hook events as Rust builds them. */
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
            h.pushesAndLeads();
            h.dropsAndPicks();
            h.itemsOnTheGround();
            h.breaksAndRespawns();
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

    // A ride fires the vehicle event and the entity event.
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

    // A refused jump answers the changed place.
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
        spawn.i64();
        assertEquals(1, spawn.i32());
        assertTrue(spawn.text().contains("moved"));
        fire(159, spot(new Wire.Writer().i32(0).i32(STEVE).text("PLAYER_RESPAWN").i32(0).i32(0), 0, 0, 0).i32(0).i32(0));
        fire(160, new Wire.Writer().i32(0).i32(STEVE).bytes(stone).i32(12));
        assertEquals(List.of("shear 1", "old BED", "new BED true", "old RESET", "new PLAYER_RESPAWN true", "stop 12"),
                seen);
        seen.clear();
    }

    private static Wire.Writer dbl(Wire.Writer w, double... values) {
        for (double v : values) {
            w.i64(Double.doubleToLongBits(v));
        }
        return w;
    }

    private static double dbl(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    // The Bukkit event sees the push first and the Paper event sees what it left.
    private void pushesAndLeads() throws Exception {
        on(EntityAddToWorldEvent.class, e -> seen.add("add " + e.getEntity().getType()));
        on(EntityRemoveFromWorldEvent.class, e -> seen.add("remove " + e.getEntity().getType()));
        on(org.bukkit.event.entity.EntityKnockbackEvent.class, e -> {
            seen.add("old " + e.getCause() + " " + e.getKnockback().getX());
            e.setFinalKnockback(e.getFinalKnockback().add(new Vector(1, 0, 0)));
        });
        on(EntityKnockbackEvent.class, e -> {
            seen.add(e.getClass().getSimpleName() + " " + e.getKnockback().getX());
            e.setKnockback(e.getKnockback().multiply(2));
        });
        on(PlayerLeashEntityEvent.class, e -> e.setCancelled(e.getHand() == EquipmentSlot.OFF_HAND));
        on(EntityUnleashEvent.class, e -> {
            seen.add(e.getClass().getSimpleName() + " " + e.getReason());
            e.setDropLeash(false);
        });
        on(EntityDyeEvent.class, e -> {
            seen.add(e.getClass().getSimpleName() + " " + e.getColor());
            e.setColor(DyeColor.RED);
        });
        fire(161, zombie(new Wire.Writer().i32(0)));
        fire(162, zombie(new Wire.Writer().i32(0)));
        Wire.Writer alone = zombie(new Wire.Writer().i32(0)).i32(-1).text("DAMAGE");
        assertEquals(3.0, dbl(result(fire(163, dbl(alone, 0.4, 0.5, 0, 0).i32(-1)))));
        Wire.Writer hit = zombie(new Wire.Writer().i32(0)).i32(STEVE).text("ENTITY_ATTACK");
        assertEquals(3.0, dbl(result(fire(163, dbl(hit, 0.4, 0.5, 0, 0).i32(STEVE)))));
        Wire.Writer shove = zombie(new Wire.Writer().i32(0)).i32(STEVE).text("PUSH");
        assertEquals(1.0, dbl(result(fire(163, dbl(shove, 0.4, 0.5, 0, 0).i32(STEVE)))));
        assertEquals(1, fire(164, mob(zombie(new Wire.Writer().i32(0)), "minecraft:leash_knot").i32(STEVE).i32(1))[0]);
        assertEquals(0, result(fire(165, zombie(new Wire.Writer().i32(0)).text("DISTANCE").i32(-1).i32(1).i32(0))).i32());
        assertEquals(0, result(fire(165, zombie(new Wire.Writer().i32(0)).text("PLAYER_UNLEASH").i32(STEVE).i32(1).i32(0))).i32());
        Wire.Writer sheep = mob(new Wire.Writer().i32(0), "minecraft:sheep").i32(STEVE).i32(11);
        assertEquals(DyeColor.RED.ordinal(), result(fire(166, sheep)).i32());
        fire(166, mob(new Wire.Writer().i32(0), "minecraft:wolf").i32(STEVE).i32(0));
        assertEquals(List.of("add ZOMBIE", "remove ZOMBIE", "old DAMAGE 0.5", "EntityKnockbackEvent 1.5",
                "old ENTITY_ATTACK 0.5", "EntityKnockbackByEntityEvent 1.5", "EntityPushedByEntityAttackEvent 0.5",
                "EntityUnleashEvent DISTANCE", "PlayerUnleashEntityEvent PLAYER_UNLEASH", "SheepDyeWoolEvent BLUE",
                "EntityDyeEvent WHITE"), seen);
        seen.clear();
    }

    private void dropsAndPicks() throws Exception {
        on(PlayerInputEvent.class, e -> seen.add("keys " + e.getInput().isForward() + " " + e.getInput().isJump()));
        on(PlayerPostRespawnEvent.class, e -> seen.add("back " + e.getRespawnedLocation().getY() + " " + e.isBedSpawn()
                + " " + e.getRespawnReason()));
        on(BlockDropItemEvent.class, e -> {
            seen.add("drops " + e.getItems().size() + " " + e.getBlockState().getType());
            e.getItems().removeFirst();
            e.getItems().getFirst().getItemStack().setAmount(5);
        });
        on(PlayerRiptideEvent.class, e -> e.setCancelled(e.getVelocity().getY() == 2));
        on(PrePlayerAttackEntityEvent.class, e -> e.setCancelled(!e.willAttack()));
        on(PlayerPickItemEvent.class, e -> {
            seen.add(e.getClass().getSimpleName() + " " + e.getSourceSlot());
            e.setTargetSlot(8);
            e.setSourceSlot(-1);
        });
        on(PlayerItemGroupCooldownEvent.class, e -> {
            seen.add(e.getClass().getSimpleName() + " " + e.getCooldownGroup());
            e.setCooldown(e.getCooldown() * 2);
        });
        byte[] stone = ItemCodec.encode(new ItemStack(Material.STONE));
        fire(167, new Wire.Writer().i32(0).i32(STEVE).i32(17));
        fire(168, spot(new Wire.Writer().i32(0).i32(STEVE).i32(0), 1, 70, 1).i32(1).i32(0).text("DEATH"));
        Wire.Writer broken = new Wire.Writer().i32(0).i32(STEVE).i32(1).i32(64).i32(1).i32(STONE).i32(2);
        item(broken, 301).bytes(stone);
        item(broken, 302).bytes(stone);
        Wire.Reader left = result(fire(169, broken));
        assertEquals(1, left.i32());
        assertEquals(302, left.i32());
        assertEquals(5, ItemCodec.decode(left.bytes()).getAmount());
        assertEquals(1, fire(170, dbl(new Wire.Writer().i32(0).i32(STEVE).bytes(stone), 0, 2, 0))[0]);
        assertEquals(1, fire(171, zombie(new Wire.Writer().i32(0).i32(STEVE)).i32(0))[0]);
        assertEquals(0, fire(171, zombie(new Wire.Writer().i32(0).i32(STEVE)).i32(1))[0]);
        Wire.Reader slots = result(fire(172, new Wire.Writer().i32(0).i32(STEVE).i32(0).i32(1).i32(64).i32(1)
                .bytes(stone).i32(0).i32(3).i32(20)));
        assertEquals(8, slots.i32());
        assertEquals(-1, slots.i32());
        fire(172, zombie(new Wire.Writer().i32(0).i32(STEVE).i32(1)).bytes(stone).i32(0).i32(3).i32(-1));
        assertEquals(40, result(fire(173, new Wire.Writer().i32(0).i32(STEVE).text("minecraft:ender_pearl")
                .text("minecraft:ender_pearl").i32(20))).i32());
        fire(173, new Wire.Writer().i32(0).i32(STEVE).text("").text("shop:wand").i32(20));
        assertEquals(List.of("keys true true", "back 70.0 true DEATH", "drops 2 STONE", "PlayerPickBlockEvent 20",
                "PlayerPickEntityEvent -1", "PlayerItemCooldownEvent minecraft:ender_pearl",
                "PlayerItemGroupCooldownEvent shop:wand"), seen);
        seen.clear();
    }

    private static Wire.Writer item(Wire.Writer w, int id) {
        return dbl(w.i32(id).text("minecraft:item"), 1, 64, 1);
    }

    // Five of eight stones fit and the events about them show only those.
    private void itemsOnTheGround() throws Exception {
        boolean[] change = {false};
        on(PlayerDropItemEvent.class, e -> {
            seen.add("drop " + e.getItemDrop().getItemStack().getAmount());
            e.getItemDrop().setItemStack(new ItemStack(Material.GOLD_BLOCK));
        });
        on(PlayerAttemptPickupItemEvent.class, e -> seen.add("attempt " + e.getItem().getItemStack().getAmount()));
        on(PlayerPickupItemEvent.class, e -> seen.add("player " + e.getItem().getItemStack().getAmount()
                + " " + e.getRemaining()));
        on(EntityPickupItemEvent.class, e -> {
            seen.add("entity " + e.getItem().getItemStack().getAmount());
            if (change[0]) {
                e.getItem().getItemStack().setAmount(1);
            }
        });
        on(ItemSpawnEvent.class, e -> e.getEntity().setItemStack(new ItemStack(Material.GOLD_BLOCK)));
        byte[] eight = ItemCodec.encode(new ItemStack(Material.STONE, 8));
        Wire.Reader dropped = result(fire(19, dbl(new Wire.Writer().i32(STEVE).bytes(eight).i32(301), 1, 64, 1)));
        assertEquals(Material.GOLD_BLOCK, ItemCodec.decode(dropped.bytes()).getType());
        byte[] same = fire(32, dbl(new Wire.Writer().i32(STEVE).bytes(eight).i32(301), 1, 64, 1).i32(3));
        assertArrayEquals(new byte[] {4}, same);
        change[0] = true;
        byte[] fewer = fire(32, dbl(new Wire.Writer().i32(STEVE).bytes(eight).i32(301), 1, 64, 1).i32(3));
        assertEquals(6, fewer[0]);
        assertEquals(1, ItemCodec.decode(result(fewer).bytes()).getAmount());
        fire(32, dbl(new Wire.Writer().i32(STEVE).bytes(eight).i32(301), 1, 64, 1).i32(8));
        Wire.Reader joins = result(fire(124, item(new Wire.Writer().i32(0), 301).bytes(eight)));
        assertEquals(Material.GOLD_BLOCK, ItemCodec.decode(joins.bytes()).getType());
        assertEquals(List.of("drop 8", "attempt 8", "player 5 3", "entity 5", "attempt 8", "player 5 3", "entity 5",
                "attempt 8"), seen);
        seen.clear();
    }

    private void breaksAndRespawns() throws Exception {
        on(BlockBreakEvent.class, e -> {
            seen.add("break " + e.getExpToDrop());
            e.setExpToDrop(0);
        });
        on(PlayerRespawnEvent.class, e -> {
            seen.add("respawn " + e.isAnchorSpawn() + " " + e.getRespawnReason());
            e.setRespawnLocation(e.getRespawnLocation().add(0, 5, 0));
        });
        Wire.Reader broken = result(fire(16, new Wire.Writer().i32(STEVE).i32(1).i32(64).i32(1).i32(STONE).i32(7)));
        assertEquals(1, broken.i32());
        assertEquals(0, broken.i32(), "no experience is a choice too");
        byte[] moved = fire(28, spot(new Wire.Writer().i32(STEVE).i32(0), 1, 70, 1).i32(0).i32(1).text("END_PORTAL"));
        assertEquals(2, moved[0]);
        Wire.Reader to = result(moved);
        assertEquals(0, to.i32());
        assertEquals(1.0, dbl(to));
        assertEquals(75.0, dbl(to));
        assertEquals(List.of("break 7", "respawn true END_PORTAL"), seen);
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
    static void withHostCalls(Callable<Void> check) throws Exception {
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

    // A listener offers a pack and asks for a cookie.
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
        joining.i32(1).text("127.0.0.1").i32(5000).i32(1).text("127.0.0.1").i32(6000).i32(0);
        joining.text("play.example.com:25565").i32(0).text("Alex").i64(3).i64(4).i64(0).text("vanilla");
        joining.text("en_us").i32(12).i32(0).i32(1).i32(127).i32(1).i32(0).i32(1).i32(0).i32(1).text("shop:main");
        fireAsync(153, joining);
        fireAsync(154, new Wire.Writer().i32(40).i32(0).i64(1).i64(2).i32(3));
        fireAsync(154, new Wire.Writer().i32(40).i32(0).i64(1).i64(2).i32(0));
        fireAsync(154, new Wire.Writer().i32(40).i32(1).text("shop:id").i32(1).bytes(new byte[] {5}));
        assertEquals(List.of("Alex 5000 play.example.com 12", "true ACCEPTED", "true SUCCESSFULLY_LOADED"), seen);
        assertArrayEquals(new byte[] {5}, cookies.get(0).get(5, TimeUnit.SECONDS));
        assertTrue(held.get(0).isConnected());
        assertEquals(Set.of("shop:main"), held.get(0).getListeningPluginChannels());
        seen.clear();
        on(PlayerCustomClickEvent.class, e -> seen.add("click " + e.getIdentifier().asString() + " "
                + (e.getCommonConnection() == held.get(0))));
        fire(154, new Wire.Writer().i32(40).i32(3).text("shop:buy").i32(0));
        assertEquals(List.of("click shop:buy true"), seen);
        messages(joining, held.get(0));
        fireAsync(154, new Wire.Writer().i32(40).i32(2));
        assertFalse(held.get(0).isConnected());
        assertTrue(cookies.get(1).isCompletedExceptionally(), "nothing answers a connection that ended");
        seen.clear();
        return null;
    }

    // Plugin messages before the join.
    private void messages(Wire.Writer joining, PlayerConfigurationConnection connection) throws Exception {
        Messenger messenger = Bukkit.getMessenger();
        PluginMessageListener listener = new PluginMessageListener() {
            @Override
            public void onPluginMessageReceived(String channel, Player player, byte[] message) {
                seen.add("player");
            }

            @Override
            public void onPluginMessageReceived(String channel, PlayerConnection from, byte[] message) {
                seen.add(channel + " " + message.length + " " + (from == connection));
            }
        };
        seen.clear();
        messenger.registerIncomingPluginChannel(plugin, "shop:talk", listener);
        messenger.registerOutgoingPluginChannel(plugin, "shop:main");
        messenger.registerOutgoingPluginChannel(plugin, "shop:other");
        assertTrue(List.of(FakeRust.announced.split("\0")).contains("shop:talk"));
        byte[] from = joining.toBytes();
        for (String channel : List.of("shop:talk", "shop:unheard", "minecraft:register")) {
            fire(154, new Wire.Writer().i32(40).i32(4).raw(from).text(channel).bytes(new byte[] {1, 2, 3}));
        }
        assertEquals(List.of("shop:talk 3 true"), seen);

        // Only channels the client listed get a message.
        FakeRust.ORDERS.clear();
        connection.sendPluginMessage(plugin, "shop:other", new byte[] {4});
        assertTrue(FakeRust.ORDERS.isEmpty());
        connection.sendPluginMessage(plugin, "shop:main", new byte[] {4});
        Wire.Reader order = new Wire.Reader(FakeRust.ORDERS.getFirst());
        assertEquals(40, order.i32());
        assertEquals(5, order.i32());
        assertEquals("shop:main", order.text());
        assertArrayEquals(new byte[] {4}, order.bytes());

        messenger.unregisterIncomingPluginChannel(plugin, "shop:talk");
        messenger.unregisterOutgoingPluginChannel(plugin, "shop:main");
        messenger.unregisterOutgoingPluginChannel(plugin, "shop:other");
        assertFalse(List.of(FakeRust.announced.split("\0")).contains("shop:talk"));
        seen.clear();
    }

    // Fires one event on this thread.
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

    // Grow and fade carry the new state.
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

    // Ignite with a source block and no entity.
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

    // A sponge listener may drop blocks from the list.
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

    // A redirected teleport.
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
            seen.add("skip " + e.getClock().getKey().getKey() + " " + e.getSkipReason() + " " + e.getSkipAmount());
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
        byte[] skip = fire(136, new Wire.Writer().i32(0).i32(3).i32(1).text("COMMAND").i64(1000));
        assertEquals(100, result(skip).i64());
        assertEquals(List.of("teleport 70.0", "vehicle OAK_BOAT 4.0 by null", "skip the_end COMMAND 1000"), seen);
        seen.clear();
    }

    /** Hook answers for breeding. */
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

    // The rest of a hit source without an event damager.
    private static Wire.Writer plain(Wire.Writer w) {
        return known(w, -1, "").text("").i32(0).i32(0).i32(0);
    }

    // The damage of a hit on something that only loses what it takes.
    private static Wire.Writer bare(Wire.Writer w, double raw) {
        return dbl(w, raw).i32(0).i32(0);
    }

    // A hit names the entity that dealt it and who is behind it.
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
        assertEquals(3.0, Double.longBitsToDouble(result(fire(20, bare(shot, 4))).i64()));
        Wire.Writer bite = known(known(new Wire.Writer().i32(STEVE), 902, "minecraft:zombie"), 902,
                "minecraft:zombie").text("minecraft:mob_attack");
        fire(20, bare(plain(bite), 4));
        assertTrue(Bukkit.getPlayer("Steve").getLastDamageCause() instanceof EntityDamageByEntityEvent);
        Wire.Writer blast = known(known(new Wire.Writer().i32(STEVE), -1, ""), 903, "minecraft:creeper")
                .text("minecraft:explosion");
        fire(20, bare(plain(blast), 4));
        Wire.Writer bed = known(known(new Wire.Writer().i32(STEVE), -1, ""), -1, "")
                .text("minecraft:bad_respawn_point");
        known(bed, -1, "").text("").i32(1).i32(0).i32(1).i32(64).i32(1).i32(1);
        fire(20, bare(dbl(dbl(dbl(bed, 1.5), 64.5), 1.5), 4));
        byte[] door = fire(114, at(zombie(new Wire.Writer().i32(0)), 1, 64, 1).i32(0).i32(0).i32(1));
        assertEquals(1, door[0] & 1, "a cancelled door");
        assertEquals(List.of("shot SNOWBALL by Steve", "hurt PROJECTILE by ARROW behind SKELETON true",
                "hurt ENTITY_ATTACK by ZOMBIE behind ZOMBIE false", "hurt ENTITY_EXPLOSION by CREEPER behind - true",
                "hurt BLOCK_EXPLOSION by - behind - false", "change false", "door ZOMBIE AIR"), seen);
        seen.clear();
    }

    // A weather change cancels directly.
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
