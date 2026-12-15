package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;

import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.event.entity.EntityConstructEvent;
import io.papermc.paper.event.entity.EntityFertilizeEggEvent;
import io.papermc.paper.event.entity.FishHookStateChangeEvent;
import io.papermc.paper.event.entity.ItemTransportingEntitySortEvent;
import io.papermc.paper.event.entity.ItemTransportingEntityValidateTargetEvent;
import io.papermc.paper.event.entity.SulfurCubeSwallowItemEvent;
import io.papermc.paper.event.entity.WardenAngerChangeEvent;
import io.papermc.paper.event.player.PlayerFailMoveEvent;
import io.papermc.paper.event.player.PlayerMapFilledEvent;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.event.Event;
import org.bukkit.event.block.InventoryBlockStartEvent;
import org.bukkit.event.entity.SpawnerSpawnEvent;
import org.bukkit.event.entity.TrialSpawnerSpawnEvent;
import org.bukkit.event.inventory.FurnaceStartSmeltEvent;
import org.bukkit.event.vehicle.VehicleBlockCollisionEvent;
import org.bukkit.event.vehicle.VehicleUpdateEvent;
import org.bukkit.event.world.GenericGameEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;

/** Payloads of the events of mobs at work, vehicles, maps and moves as Rust builds them. */
final class RoamEventHarness extends BodyEventHarness {

    private static final int TRIAL_SPAWNER = 65;

    private RoamEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        RoamEventHarness h = new RoamEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.creatures();
            h.golems();
            h.parents();
            h.vehicles();
            h.vibrations();
            h.maps();
            h.failedMoves();
            h.trials();
            h.sharedListeners();
        } finally {
            h.forget();
        }
    }

    private static Wire.Writer player() {
        return new Wire.Writer().i32(0).i32(STEVE);
    }

    private void creatures() throws Exception {
        on(FishHookStateChangeEvent.class, e -> seen.add("hook " + e.getNewHookState()));
        on(WardenAngerChangeEvent.class, e -> {
            seen.add(e.getTarget().getType() + " " + e.getOldAnger() + " to " + e.getNewAnger());
            e.setNewAnger(40);
        });
        on(SulfurCubeSwallowItemEvent.class, e -> {
            seen.add(e.getOldItem().getType() + " then " + e.getNewItem().getType());
            e.setNewItem(new ItemStack(Material.STONE, 2));
        });
        fire(297, who(110, "fishing_bobber").text("BOBBING"));
        assertEquals(40, rest(fire(298, entity(who(111, "warden"), 112, "pig").i32(10).i32(200))).i32());
        byte[] none = ItemCodec.encode(ItemStack.empty());
        Wire.Reader out = rest(fire(299, who(113, "sulfur_cube").i32(STEVE).bytes(none).bytes(GOLD)));
        assertEquals(1, out.i32());
        assertEquals(2, amount(out));
        expect("hook BOBBING", "PIG 10 to 150", "AIR then GOLD_BLOCK");
    }

    private void golems() throws Exception {
        on(ItemTransportingEntityValidateTargetEvent.class, e -> {
            seen.add("target " + spot(e.getBlock()) + " " + e.isAllowed());
            e.setAllowed(false);
        });
        on(ItemTransportingEntitySortEvent.class, e -> e.setResult(Event.Result.DENY));
        assertEquals(1, fire(300, who(114, "copper_golem").i32(1).i32(2).i32(3))[0]);
        assertEquals(0, fire(301, who(114, "copper_golem").bytes(GOLD).i32(1).i32(2).i32(3)).length);
        expect("target 1 2 3 true");
    }

    private void parents() throws Exception {
        on(EntityFertilizeEggEvent.class, e -> {
            seen.add(e.getMother().getEntityId() + " and " + e.getFather().getEntityId() + " "
                    + e.getBreeder() + " " + e.getBredWith() + " " + e.getExperience());
            e.setExperience(9);
        });
        on(EntityConstructEvent.class, e -> {
            seen.add(e.getEntity().getType() + " of " + e.getBlocks().stream().map(BlockEventHarness::spot).toList());
            refuse(e);
        });
        byte[] none = ItemCodec.encode(ItemStack.empty());
        Wire.Writer eggs = entity(who(115, "turtle"), 116, "turtle").i32(-1).bytes(none).i32(3);
        assertEquals(9, rest(fire(302, eggs)).i32());
        assertEquals(1, fire(303, who(117, "snow_golem").i32(2).i32(1).i32(2).i32(3).i32(1).i32(1).i32(3))[0]);
        expect("115 and 116 null null 3", "SNOW_GOLEM of [1 2 3, 1 1 3]");
    }

    private void vehicles() throws Exception {
        on(VehicleBlockCollisionEvent.class, e -> seen.add(spot(e.getBlock()) + " at " + e.getVelocity().getX()));
        on(VehicleUpdateEvent.class, e -> seen.add("update " + e.getVehicle().getType()));
        fire(304, doubles(who(118, "oak_boat").i32(1).i32(2).i32(3), 0.5, 0, 0));
        fire(305, who(119, "minecart"));
        expect("1 2 3 at 0.5", "update MINECART");
    }

    // A trial spawner asks with its own event.
    private void trials() throws Exception {
        on(SpawnerSpawnEvent.class, e -> seen.add("spawner"));
        on(TrialSpawnerSpawnEvent.class, e -> {
            seen.add(e.getEntityType() + " of " + spot(e.getTrialSpawner().getBlock()));
            refuse(e);
        });
        long key = FakeRust.blockKey(0, 63, 0);
        FakeRust.BLOCKS.put(key, TRIAL_SPAWNER);
        Wire.Writer pig = new Wire.Writer().text("minecraft:pig").text("TRIAL_SPAWNER").i32(0);
        assertEquals(2, fire(38, doubles(pig, 0.5, 64, 0.5).i32(-1).i32(0).i32(63).i32(0))[0]);
        FakeRust.BLOCKS.remove(key);
        expect("PIG of 0 63 0");
    }

    private void vibrations() throws Exception {
        on(GenericGameEvent.class, e -> {
            seen.add(e.getEvent().getKey() + " " + e.getLocation().getX() + " " + e.getEntity() + " " + e.getRadius());
            e.setRadius(3);
        });
        Wire.Writer in = doubles(new Wire.Writer().i32(0).text("minecraft:step"), 1.5, 2, 3.5);
        assertEquals(3, rest(fire(306, doubles(in.i32(-1).text(""), 0, 0, 0).i32(16))).i32());
        expect("minecraft:step 1.5 null 16");
    }

    private void maps() throws Exception {
        on(PlayerMapFilledEvent.class, e -> {
            seen.add(e.getOriginalItem().getType() + " to " + e.getCreatedMap().getType());
            e.setCreatedMap(new ItemStack(Material.STONE, 2));
        });
        assertEquals(2, amount(rest(fire(307, player().bytes(GOLD).bytes(STONES)))));
        expect("GOLD_BLOCK to STONE");
    }

    private void failedMoves() throws Exception {
        on(PlayerFailMoveEvent.class, e -> {
            seen.add(e.getFailReason() + " " + e.isAllowed() + " " + e.getLogWarning() + " " + place(e.getTo()));
            e.setAllowed(true);
            e.setLogWarning(false);
        });
        Wire.Writer in = player().text("MOVED_TOO_QUICKLY").i32(0).i32(1);
        Wire.Reader out = rest(fire(309, doubles(in, 1, 2, 3, 0, 0, 40, 2, 3, 0, 0)));
        assertEquals(1, out.i32());
        assertEquals(0, out.i32());
        expect("MOVED_TOO_QUICKLY false true 40.0 2.0 3.0 0.0 0.0");
    }

    // Listening for the base event of furnaces, brewing stands and campfires hears them all.
    private void sharedListeners() {
        assertEquals(InventoryBlockStartEvent.getHandlerList(), FurnaceStartSmeltEvent.getHandlerList());
    }
}
