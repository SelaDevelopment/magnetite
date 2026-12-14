package dev.magnetite.bridge.tile;

import io.papermc.paper.block.MovingPiston;
import java.util.List;
import java.util.Map;
import org.bukkit.Nameable;
import org.bukkit.block.Banner;
import org.bukkit.block.Barrel;
import org.bukkit.block.Beacon;
import org.bukkit.block.Beehive;
import org.bukkit.block.Bell;
import org.bukkit.block.BlastFurnace;
import org.bukkit.block.BlockState;
import org.bukkit.block.BrewingStand;
import org.bukkit.block.BrushableBlock;
import org.bukkit.block.CalibratedSculkSensor;
import org.bukkit.block.Campfire;
import org.bukkit.block.Chest;
import org.bukkit.block.ChiseledBookshelf;
import org.bukkit.block.CommandBlock;
import org.bukkit.block.Comparator;
import org.bukkit.block.Conduit;
import org.bukkit.block.CopperGolemStatue;
import org.bukkit.block.Crafter;
import org.bukkit.block.CreakingHeart;
import org.bukkit.block.CreatureSpawner;
import org.bukkit.block.DaylightDetector;
import org.bukkit.block.DecoratedPot;
import org.bukkit.block.Dispenser;
import org.bukkit.block.Dropper;
import org.bukkit.block.EnchantingTable;
import org.bukkit.block.EndGateway;
import org.bukkit.block.EnderChest;
import org.bukkit.block.Furnace;
import org.bukkit.block.HangingSign;
import org.bukkit.block.Hopper;
import org.bukkit.block.Jigsaw;
import org.bukkit.block.Jukebox;
import org.bukkit.block.Lectern;
import org.bukkit.block.Lidded;
import org.bukkit.block.Lockable;
import org.bukkit.block.PotentSulfur;
import org.bukkit.block.SculkCatalyst;
import org.bukkit.block.SculkSensor;
import org.bukkit.block.SculkShrieker;
import org.bukkit.block.Shelf;
import org.bukkit.block.ShulkerBox;
import org.bukkit.block.Sign;
import org.bukkit.block.Skull;
import org.bukkit.block.Smoker;
import org.bukkit.block.Structure;
import org.bukkit.block.TestBlock;
import org.bukkit.block.TestInstanceBlock;
import org.bukkit.block.TileState;
import org.bukkit.block.TrialSpawner;
import org.bukkit.block.Vault;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.loot.Lootable;
import org.jspecify.annotations.Nullable;

/** The Bukkit interface of each block entity type and the code that answers its methods. */
public final class TileTypes {

    /** Marker for calls no code of the type answers. */
    public static final Object UNHANDLED = new Object();

    private static final Map<String, Class<? extends BlockState>> SHAPES = Map.ofEntries(
            Map.entry("banner", Banner.class),
            Map.entry("barrel", Barrel.class),
            Map.entry("beacon", Beacon.class),
            Map.entry("beehive", Beehive.class),
            Map.entry("bell", Bell.class),
            Map.entry("blast_furnace", BlastFurnace.class),
            Map.entry("brewing_stand", BrewingStand.class),
            Map.entry("brushable_block", BrushableBlock.class),
            Map.entry("calibrated_sculk_sensor", CalibratedSculkSensor.class),
            Map.entry("campfire", Campfire.class),
            Map.entry("chest", Chest.class),
            Map.entry("chiseled_bookshelf", ChiseledBookshelf.class),
            Map.entry("command_block", CommandBlock.class),
            Map.entry("comparator", Comparator.class),
            Map.entry("conduit", Conduit.class),
            Map.entry("copper_golem_statue", CopperGolemStatue.class),
            Map.entry("crafter", Crafter.class),
            Map.entry("creaking_heart", CreakingHeart.class),
            Map.entry("daylight_detector", DaylightDetector.class),
            Map.entry("decorated_pot", DecoratedPot.class),
            Map.entry("dispenser", Dispenser.class),
            Map.entry("dropper", Dropper.class),
            Map.entry("enchanting_table", EnchantingTable.class),
            Map.entry("end_gateway", EndGateway.class),
            Map.entry("ender_chest", EnderChest.class),
            Map.entry("furnace", Furnace.class),
            Map.entry("hanging_sign", HangingSign.class),
            Map.entry("hopper", Hopper.class),
            Map.entry("jigsaw", Jigsaw.class),
            Map.entry("jukebox", Jukebox.class),
            Map.entry("lectern", Lectern.class),
            Map.entry("mob_spawner", CreatureSpawner.class),
            Map.entry("piston", MovingPiston.class),
            Map.entry("potent_sulfur", PotentSulfur.class),
            Map.entry("sculk_catalyst", SculkCatalyst.class),
            Map.entry("sculk_sensor", SculkSensor.class),
            Map.entry("sculk_shrieker", SculkShrieker.class),
            Map.entry("shelf", Shelf.class),
            Map.entry("shulker_box", ShulkerBox.class),
            Map.entry("sign", Sign.class),
            Map.entry("skull", Skull.class),
            Map.entry("smoker", Smoker.class),
            Map.entry("structure_block", Structure.class),
            Map.entry("test_block", TestBlock.class),
            Map.entry("test_instance_block", TestInstanceBlock.class),
            Map.entry("trapped_chest", Chest.class),
            Map.entry("trial_spawner", TrialSpawner.class),
            Map.entry("vault", Vault.class));

    private record Part(Class<?> type, TileCode code) {
    }

    // Asked in order, the types of their own first and what several types share after them.
    private static final List<Part> PARTS = List.of(
            new Part(Skull.class, new SkullCode()),
            new Part(Sign.class, new SignCode()),
            new Part(Furnace.class, new FurnaceCode()),
            new Part(CreatureSpawner.class, new SpawnerCode()),
            new Part(Banner.class, new BannerCode()),
            new Part(Beacon.class, new BeaconCode()),
            new Part(Beehive.class, new HiveCode()),
            new Part(Bell.class, new BellCode()),
            new Part(BrewingStand.class, new BrewingCode()),
            new Part(BrushableBlock.class, new BrushableCode()),
            new Part(Campfire.class, new CampfireCode()),
            new Part(Chest.class, new ChestCode()),
            new Part(ChiseledBookshelf.class, new BookshelfCode()),
            new Part(CommandBlock.class, new CommandCode()),
            new Part(Conduit.class, new ConduitCode()),
            new Part(Crafter.class, new CrafterCode()),
            new Part(CreakingHeart.class, new HeartCode()),
            new Part(DecoratedPot.class, new PotCode()),
            new Part(Dispenser.class, new DispenserCode()),
            new Part(Dropper.class, new DispenserCode()),
            new Part(EndGateway.class, new GatewayCode()),
            new Part(EnderChest.class, new EnderChestCode()),
            new Part(Hopper.class, new HopperCode()),
            new Part(Jukebox.class, new JukeboxCode()),
            new Part(Lectern.class, new LecternCode()),
            new Part(MovingPiston.class, new PistonCode()),
            new Part(SculkCatalyst.class, new SculkCode()),
            new Part(SculkSensor.class, new SculkCode()),
            new Part(SculkShrieker.class, new SculkCode()),
            new Part(ShulkerBox.class, new ShulkerCode()),
            new Part(Structure.class, new StructureCode()),
            new Part(TrialSpawner.class, new TrialSpawnerCode()),
            new Part(Vault.class, new VaultCode()),
            new Part(Lidded.class, new LidCode()),
            new Part(Lootable.class, new LootCode()),
            new Part(Lockable.class, new LockCode()),
            new Part(Nameable.class, new NameCode()));

    private TileTypes() {
    }

    /** Returns the interface of the states of a block entity type, plain for a block without one. */
    public static Class<? extends BlockState> shape(@Nullable String kind) {
        if (kind == null) {
            return BlockState.class;
        }
        return SHAPES.getOrDefault(kind.substring(kind.indexOf(':') + 1), TileState.class);
    }

    /** Answers a method of the type of a state, or returns the unhandled marker. */
    public static @Nullable Object call(TileAccess t, String name, Object[] a) {
        BlockState self = t.state();
        for (Part part : PARTS) {
            if (part.type().isInstance(self)) {
                Object r = part.code().call(t, name, a);
                if (r != UNHANDLED) {
                    return r;
                }
            }
        }
        if (self instanceof InventoryHolder) {
            if (name.equals("getInventory")) {
                return t.inventory(!t.placed());
            }
            if (name.equals("getSnapshotInventory")) {
                return t.inventory(true);
            }
        }
        return UNHANDLED;
    }

    /** Drops what the block entity does not save, the stored items while loot waits to be rolled. */
    public static void settle(Map<String, Object> data) {
        if (data.get("LootTable") instanceof String) {
            data.remove("Items");
            data.remove("item");
        }
    }

    /** Lets the block act on the data an update just wrote. */
    public static void updated(TileAccess t) {
        BlockState self = t.state();
        if (self instanceof Jukebox) {
            t.act(TileAction.SONG, JukeboxCode.RELOAD, 0);
        } else if (self instanceof Lectern) {
            t.act(TileAction.PAGE, 0, 0);
        }
    }
}
