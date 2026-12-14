package dev.magnetite.testplugin;

import java.lang.reflect.Array;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.TreeSet;
import java.util.UUID;
import java.util.function.Consumer;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.DyeColor;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.block.Banner;
import org.bukkit.block.Barrel;
import org.bukkit.block.Beacon;
import org.bukkit.block.Beehive;
import org.bukkit.block.Bell;
import org.bukkit.block.Block;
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
import org.bukkit.block.PotentSulfur;
import org.bukkit.block.SculkCatalyst;
import org.bukkit.block.SculkSensor;
import org.bukkit.block.SculkShrieker;
import org.bukkit.block.Shelf;
import org.bukkit.block.ShulkerBox;
import org.bukkit.block.Sign;
import org.bukkit.block.Skull;
import org.bukkit.block.Structure;
import org.bukkit.block.TestBlock;
import org.bukkit.block.TestInstanceBlock;
import org.bukkit.block.TileState;
import org.bukkit.block.TrialSpawner;
import org.bukkit.block.Vault;
import org.bukkit.block.banner.Pattern;
import org.bukkit.block.banner.PatternType;
import org.bukkit.block.sign.Side;
import org.bukkit.block.structure.UsageMode;
import org.bukkit.block.data.BlockData;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Bee;
import org.bukkit.entity.Creaking;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Snowball;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.BookMeta;
import org.bukkit.loot.LootTable;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.BlockVector;

/** Changes the state of every block that has a block entity behind the mt states command. */
@SuppressWarnings("deprecation")
final class StateChecks {

    private static final NamespacedKey KEY = new NamespacedKey("magnetitetest", "state");
    private static final UUID SOMEONE = new UUID(0x1234_5678_9abc_4defL, 0x8765_4321_0fed_cba9L);

    // Creakings appear at most sixteen blocks from their heart.
    private static final int FLOOR = 17;

    private final World world = Bukkit.getWorlds().getFirst();
    private final int[] base;
    private final List<String> done = new ArrayList<>();
    private final List<String> failed = new ArrayList<>();

    private StateChecks(int[] base) {
        this.base = base;
    }

    /** Runs a states subcommand, shapes lists the interfaces and anything else is the corner to build at. */
    static void run(CommandSender sender, String[] args) {
        if (args.length > 1 && args[1].equals("shapes")) {
            sender.sendMessage("states " + shapes());
            return;
        }
        int[] base = Arrays.stream(args, 1, 4).mapToInt(Integer::parseInt).toArray();
        StateChecks checks = new StateChecks(base);
        checks.all();
        sender.sendMessage("states " + (checks.failed.isEmpty() ? "ok " + String.join(" ", checks.done)
                : "failed " + String.join(" | ", checks.failed)));
    }

    // Counts the tile states, then lists those without an interface of their own and the missing methods.
    private static String shapes() {
        int tiles = 0;
        List<String> plain = new ArrayList<>();
        Set<Class<?>> seen = new HashSet<>();
        Set<String> holes = new TreeSet<>();
        for (Material type : Material.values()) {
            if (type.isLegacy() || !type.isBlock()) {
                continue;
            }
            BlockState state = type.createBlockData().createBlockState();
            if (state instanceof TileState) {
                tiles++;
                List<Class<?>> shape = List.of(state.getClass().getInterfaces());
                if (shape.contains(TileState.class)) {
                    plain.add(type.getKey().getKey());
                }
                shape.stream().filter(seen::add).forEach(s -> holes(type, s, holes));
            }
        }
        return tiles + " plain " + String.join(",", plain) + " holes "
                + (holes.isEmpty() ? "none" : String.join(",", holes));
    }

    // Calls every method of an interface with empty arguments and keeps the ones that are not implemented.
    private static void holes(Material type, Class<?> shape, Set<String> holes) {
        for (Method method : shape.getMethods()) {
            if (Modifier.isStatic(method.getModifiers())) {
                continue;
            }
            Object[] empty = Arrays.stream(method.getParameterTypes()).map(t -> Array.get(Array.newInstance(t, 1), 0))
                    .toArray();
            try {
                method.invoke(type.createBlockData().createBlockState(), empty);
            } catch (InvocationTargetException e) {
                if (String.valueOf(e.getCause().getMessage()).contains("does not implement")) {
                    holes.add(shape.getSimpleName() + "." + method.getName());
                }
            } catch (IllegalAccessException e) {
                throw new IllegalStateException(e);
            }
        }
    }

    private static void same(String what, Object want, Object got) {
        if (!Objects.equals(want, got)) {
            throw new IllegalStateException(what + " is " + got + " and not " + want);
        }
    }

    private static ItemStack stack(Material type) {
        return new ItemStack(type);
    }

    private static LootTable loot(String key) {
        return Objects.requireNonNull(Bukkit.getLootTable(NamespacedKey.minecraft(key)), key);
    }

    // Places a block on its own, changes its state, and reads what a fresh state of it says after the update.
    private <T extends TileState> void check(String block, Class<T> type, Consumer<T> change, Consumer<T> read) {
        String name = block.replaceAll("\\[.*", "");
        int i = done.size() + failed.size();
        Block at = world.getBlockAt(base[0] + i % 8 * 3, base[1], base[2] + i / 8 * 3);
        try {
            at.setBlockData(Bukkit.createBlockData("minecraft:" + block), false);
            T state = type.cast(at.getState());
            state.getPersistentDataContainer().set(KEY, PersistentDataType.INTEGER, i);
            change.accept(state);
            same("update", true, state.update());
            T fresh = type.cast(at.getState());
            same("plugin data", i, fresh.getPersistentDataContainer().get(KEY, PersistentDataType.INTEGER));
            read.accept(fresh);
            read.accept(type.cast(fresh.copy()));
            done.add(name + "=" + at.getX() + "," + at.getY() + "," + at.getZ());
        } catch (RuntimeException | Error e) {
            StackTraceElement where = Arrays.stream(e.getStackTrace())
                    .filter(s -> s.getClassName().contains("StateChecks")).skip(1).findFirst()
                    .orElse(e.getStackTrace()[0]);
            failed.add(name + " line " + where.getLineNumber() + " " + e);
        }
    }

    private void all() {
        decorated();
        working();
        holders();
        containers();
        sculk();
        structures();
        plain();
        doubleChest();
        release();
        creaking();
    }

    private void decorated() {
        Pattern creeper = new Pattern(DyeColor.LIME, PatternType.CREEPER);
        check("red_banner", Banner.class, s -> {
            same("base", DyeColor.RED, s.getBaseColor());
            s.addPattern(new Pattern(DyeColor.BLUE, PatternType.CROSS));
            s.addPattern(creeper);
            s.customName(Component.text("Flag"));
        }, s -> {
            same("patterns", 2, s.numberOfPatterns());
            same("pattern", creeper, s.getPattern(1));
            same("name", Component.text("Flag"), s.customName());
        });
        check("oak_hanging_sign", HangingSign.class,
                s -> s.getSide(Side.BACK).line(1, Component.text("hung")),
                s -> same("line", Component.text("hung"), s.getSide(Side.BACK).line(1)));
        check("oak_sign[rotation=0]", Sign.class, s -> {
            s.getSide(Side.FRONT).setColor(DyeColor.PINK);
            s.setWaxed(true);
            s.setAllowedEditorUniqueId(SOMEONE);
        }, s -> {
            same("color", DyeColor.PINK, s.getSide(Side.FRONT).getColor());
            same("waxed", true, s.isWaxed());
            same("side", Side.FRONT, s.getInteractableSideFor(s.getX() + 0.5, s.getZ() + 9));
        });
        check("player_head", Skull.class, s -> s.customName(Component.text("Head")),
                s -> same("name", Component.text("Head"), s.customName()));
        check("enchanting_table", EnchantingTable.class, s -> s.customName(Component.text("Magic")),
                s -> same("name", Component.text("Magic"), s.customName()));
        check("decorated_pot", DecoratedPot.class, s -> {
            s.setSherd(DecoratedPot.Side.LEFT, Material.ANGLER_POTTERY_SHERD);
            s.getSnapshotInventory().setItem(stack(Material.EMERALD));
            s.startWobble(DecoratedPot.WobbleStyle.POSITIVE);
        }, s -> {
            same("sherd", Material.ANGLER_POTTERY_SHERD, s.getSherds().get(DecoratedPot.Side.LEFT));
            same("other sherd", Material.BRICK, s.getSherd(DecoratedPot.Side.BACK));
            same("item", stack(Material.EMERALD), s.getInventory().getItem());
        });
    }

    private void working() {
        check("beacon", Beacon.class, s -> {
            s.setPrimaryEffect(PotionEffectType.SPEED);
            s.setEffectRange(42);
            s.setLock("Key");
            same("near", true, s.getEntitiesInRange().isEmpty());
        }, s -> {
            same("effect", PotionEffectType.SPEED, Objects.requireNonNull(s.getPrimaryEffect()).getType());
            same("range", 42.0, s.getEffectRange());
            same("lock", "Key", s.getLock());
            same("locked", true, s.isLocked());
        });
        check("bee_nest", Beehive.class, s -> {
            s.setMaxEntities(5);
            s.setFlower(new Location(world, 1, 2, 3));
            s.addEntity(world.spawn(s.getLocation().add(0.5, 1, 0.5), Bee.class));
        }, s -> {
            same("bees", 1, s.getEntityCount());
            same("most", 5, s.getMaxEntities());
            same("flower", new Location(world, 1, 2, 3), s.getFlower());
            same("sedated", false, s.isSedated());
        });
        check("bell", Bell.class, s -> {
            same("rung", true, s.ring());
            same("shaking", true, s.isShaking());
        }, s -> same("resonating", false, s.isResonating()));
        check("campfire", Campfire.class, s -> {
            s.setItem(1, stack(Material.BEEF));
            s.setCookTimeTotal(1, 600);
            s.setCookTime(1, 20);
            same("stopped before", false, s.stopCooking(1));
        }, s -> {
            same("item", stack(Material.BEEF), s.getItem(1));
            same("no item", null, s.getItem(0));
            same("total", 600, s.getCookTimeTotal(1));
            same("stopped", true, s.isCookingDisabled(1));
        });
        check("command_block", CommandBlock.class, s -> {
            s.setCommand("say hello");
            s.setName("Robot");
            s.setSuccessCount(3);
        }, s -> {
            same("command", "say hello", s.getCommand());
            same("name", "Robot", s.getName());
            same("success", 3, s.getSuccessCount());
        });
        check("conduit", Conduit.class, s -> {
            same("active", false, s.isActive());
            s.setTarget(world.spawn(s.getLocation().add(0.5, 1, 0.5), Bee.class));
        }, s -> {
            same("area", 17.0, s.getHuntingArea().getWidthX());
            same("target", EntityType.BEE, Objects.requireNonNull(s.getTarget()).getType());
        });
        check("creaking_heart", CreakingHeart.class, s -> s.setCreaking(null),
                s -> same("creaking", null, s.getCreaking()));
        check("end_gateway", EndGateway.class, s -> {
            s.setExitLocation(new Location(world, 7, 70, -7));
            s.setExactTeleport(true);
            s.setAge(250);
        }, s -> {
            same("exit", new Location(world, 7, 70, -7), s.getExitLocation());
            same("exact", true, s.isExactTeleport());
            same("age", 250L, s.getAge());
        });
        check("ender_chest", EnderChest.class, s -> {
            same("open before", false, s.isOpen());
            s.open();
            same("open", true, s.isOpen());
            s.close();
        }, s -> {
            same("closed", false, s.isOpen());
            same("blocked", false, s.isBlocked());
        });
        check("spawner", CreatureSpawner.class, s -> {
            s.setSpawnedType(EntityType.PIG);
            s.setDelay(77);
        }, s -> {
            same("type", EntityType.PIG, s.getSpawnedType());
            same("delay", 77, s.getDelay());
        });
    }

    private void holders() {
        check("jukebox", Jukebox.class, s -> {
            s.setRecord(stack(Material.MUSIC_DISC_CAT));
            same("record", true, s.hasRecord());
        }, s -> {
            same("playing", Material.MUSIC_DISC_CAT, s.getPlaying());
            same("song", true, s.isPlaying());
            same("slot", stack(Material.MUSIC_DISC_CAT), s.getInventory().getRecord());
        });
        check("lectern[has_book=true]", Lectern.class, s -> {
            ItemStack book = stack(Material.WRITTEN_BOOK);
            book.editMeta(BookMeta.class,
                    m -> m.addPages(Component.text("a"), Component.text("b"), Component.text("c")));
            s.getSnapshotInventory().setItem(0, book);
            s.setPage(9);
        }, s -> {
            same("page", 2, s.getPage());
            same("book", Material.WRITTEN_BOOK, Objects.requireNonNull(s.getInventory().getItem(0)).getType());
        });
        check("chiseled_bookshelf", ChiseledBookshelf.class, s -> {
            s.setLastInteractedSlot(4);
            s.getSnapshotInventory().setItem(2, stack(Material.BOOK));
        }, s -> {
            same("last", 4, s.getLastInteractedSlot());
            same("book", stack(Material.BOOK), s.getInventory().getItem(2));
        });
        check("oak_shelf", Shelf.class, s -> s.getInventory().setItem(1, stack(Material.APPLE)),
                s -> same("item", stack(Material.APPLE), s.getSnapshotInventory().getItem(1)));
        check("suspicious_sand", BrushableBlock.class, s -> s.setItem(stack(Material.DIAMOND)),
                s -> same("item", stack(Material.DIAMOND), s.getItem()));
        check("suspicious_gravel", BrushableBlock.class,
                s -> s.setLootTable(loot("archaeology/trail_ruins_rare"), 5),
                s -> same("table", "archaeology/trail_ruins_rare",
                        Objects.requireNonNull(s.getLootTable()).getKey().getKey()));
    }

    private void containers() {
        check("chest", Chest.class, s -> {
            same("loot before", false, s.hasLootTable());
            s.setLootTable(loot("chests/simple_dungeon"), 1234);
            s.setCustomName("Loot");
            s.setLock("Sesame");
            same("looted before", false, s.setHasPlayerLooted(SOMEONE, true));
            s.open();
            same("open", true, s.isOpen());
        }, s -> {
            same("table", "chests/simple_dungeon", Objects.requireNonNull(s.getLootTable()).getKey().getKey());
            same("seed", 1234L, s.getSeed());
            same("name", "Loot", s.getCustomName());
            same("lock", "Sesame", s.getLock());
            same("looted", true, s.hasPlayerLooted(SOMEONE));
            same("blocked", false, s.isBlocked());
        });
        check("copper_chest", Chest.class, s -> s.getInventory().setItem(3, stack(Material.COPPER_INGOT)),
                s -> same("item", stack(Material.COPPER_INGOT), s.getBlockInventory().getItem(3)));
        check("barrel", Barrel.class, s -> {
            s.setLootTable(loot("chests/simple_dungeon"));
            s.setSeed(9);
        }, s -> same("seed", 9L, s.getSeed()));
        check("purple_shulker_box", ShulkerBox.class, s -> s.setLockItem(stack(Material.STICK)), s -> {
            same("locked", true, s.isLocked());
            same("color", DyeColor.PURPLE, s.getColor());
        });
        check("hopper", Hopper.class, s -> s.setTransferCooldown(40),
                s -> same("cooldown", 40, s.getTransferCooldown()));
        check("dispenser", Dispenser.class, s -> {
            s.getInventory().setItem(0, stack(Material.STICK));
            same("dispensed", true, s.dispense());
            same("left", true, s.getInventory().isEmpty());
            Objects.requireNonNull(s.getBlockProjectileSource()).launchProjectile(Snowball.class).remove();
        }, s -> same("loot", null, s.getLootTable()));
        check("dropper", Dropper.class, s -> {
            s.getInventory().setItem(0, stack(Material.STICK));
            s.drop();
        }, s -> same("left", true, s.getInventory().isEmpty()));
        check("crafter", Crafter.class, s -> s.setSlotDisabled(4, true), s -> {
            same("disabled", true, s.isSlotDisabled(4));
            same("enabled", false, s.isSlotDisabled(5));
        });
        check("brewing_stand", BrewingStand.class, s -> {
            s.setFuelLevel(7);
            s.setRecipeBrewTime(90);
        }, s -> {
            same("fuel", 7, s.getFuelLevel());
            same("time", 90, s.getRecipeBrewTime());
        });
        check("furnace", Furnace.class, s -> {
            s.setBurnTime((short) 200);
            s.setCookSpeedMultiplier(2);
            s.getSnapshotInventory().setResult(stack(Material.IRON_INGOT));
        }, s -> {
            same("burn", (short) 200, s.getBurnTime());
            same("lit", true, s.getBlockData().getAsString().contains("lit=true"));
            same("speed", 2.0, s.getCookSpeedMultiplier());
            same("result", stack(Material.IRON_INGOT), s.getInventory().getResult());
        });
    }

    private void sculk() {
        check("sculk_catalyst", SculkCatalyst.class, s -> s.bloom(s.getBlock(), 5), s -> { });
        check("sculk_sensor", SculkSensor.class, s -> {
            same("range before", 8, s.getListenerRange());
            s.setListenerRange(3);
            s.setLastVibrationFrequency(6);
        }, s -> {
            same("range", 3, s.getListenerRange());
            same("frequency", 6, s.getLastVibrationFrequency());
        });
        check("calibrated_sculk_sensor", CalibratedSculkSensor.class, s -> { },
                s -> same("range", 16, s.getListenerRange()));
        check("sculk_shrieker", SculkShrieker.class, s -> s.setWarningLevel(2),
                s -> same("warning", 2, s.getWarningLevel()));
    }

    private void structures() {
        check("structure_block", Structure.class, s -> {
            s.setStructureName("minecraft:test");
            s.setAuthor("Someone");
            s.setStructureSize(new BlockVector(3, 4, 5));
            s.setUsageMode(UsageMode.DATA);
            s.setMetadata("note");
        }, s -> {
            same("name", "minecraft:test", s.getStructureName());
            same("author", "Someone", s.getAuthor());
            same("size", new BlockVector(3, 4, 5), s.getStructureSize());
            same("mode", UsageMode.DATA, s.getUsageMode());
            same("metadata", "note", s.getMetadata());
        });
        check("trial_spawner", TrialSpawner.class, s -> {
            s.setCooldownLength(500);
            s.setOminous(true);
            s.getNormalConfiguration().setSpawnedType(EntityType.HUSK);
            s.getNormalConfiguration().setPossibleRewards(Map.of(loot("chests/simple_dungeon"), 3));
            s.getOminousConfiguration().setBaseSimultaneousEntities(7);
        }, s -> {
            same("cooldown", 500, s.getCooldownLength());
            same("ominous", true, s.isOminous());
            same("type", EntityType.HUSK, s.getNormalConfiguration().getSpawnedType());
            same("rewards", 1, s.getNormalConfiguration().getPossibleRewards().size());
            same("mobs", 7F, s.getOminousConfiguration().getBaseSimultaneousEntities());
        });
        check("vault", Vault.class, s -> {
            s.setDeactivationRange(12);
            s.setActivationRange(9);
            s.setKeyItem(stack(Material.STICK));
            s.setLootTable(loot("chests/simple_dungeon"));
            same("rewarded before", true, s.addRewardedPlayer(SOMEONE));
        }, s -> {
            same("range", 9.0, s.getActivationRange());
            same("key", stack(Material.STICK), s.getKeyItem());
            same("table", "chests/simple_dungeon", s.getLootTable().getKey().getKey());
            same("rewarded", true, s.hasRewardedPlayer(SOMEONE));
        });
    }

    // Types without methods of their own, whose plugin data is what counts.
    private void plain() {
        check("comparator", Comparator.class, s -> { }, s -> { });
        check("copper_golem_statue", CopperGolemStatue.class, s -> { }, s -> { });
        check("daylight_detector", DaylightDetector.class, s -> { }, s -> { });
        check("jigsaw", Jigsaw.class, s -> { }, s -> { });
        check("potent_sulfur", PotentSulfur.class, s -> { }, s -> { });
        check("test_block", TestBlock.class, s -> { }, s -> { });
        check("test_instance_block", TestInstanceBlock.class, s -> { }, s -> { });
    }

    // The second half of a double chest holds the last slots and its state shows them first.
    private void doubleChest() {
        Block last = world.getBlockAt(base[0], base[1], base[2] - 3);
        Block first = last.getRelative(1, 0, 0);
        try {
            last.setBlockData(Bukkit.createBlockData("minecraft:chest[facing=north,type=left]"), false);
            first.setBlockData(Bukkit.createBlockData("minecraft:chest[facing=north,type=right]"), false);
            Chest second = (Chest) last.getState();
            same("slots", 54, second.getInventory().getSize());
            same("half", 27, second.getBlockInventory().getSize());
            second.getBlockInventory().setItem(2, stack(Material.GOLD_INGOT));
            same("joined", stack(Material.GOLD_INGOT), second.getInventory().getItem(29));
            same("first", null, ((Chest) first.getState()).getBlockInventory().getItem(2));
        } catch (RuntimeException | Error e) {
            failed.add("double chest " + e);
        }
    }

    // A heart over a wide floor always finds a place for its creaking.
    private void creaking() {
        Block at = world.getBlockAt(base[0] + 8, base[1] - 10, base[2] + 8);
        try {
            BlockData stone = Material.STONE.createBlockData();
            for (int x = -FLOOR; x <= FLOOR; x++) {
                for (int z = -FLOOR; z <= FLOOR; z++) {
                    at.getRelative(x, -1, z).setBlockData(stone, false);
                }
            }
            at.setType(Material.CREAKING_HEART);
            Creaking made = Objects.requireNonNull(((CreakingHeart) at.getState()).spawnCreaking(), "a creaking");
            same("its creaking", made, ((CreakingHeart) at.getState()).getCreaking());
            ((CreakingHeart) at.getState()).setCreaking(null);
            same("no creaking", null, ((CreakingHeart) at.getState()).getCreaking());
        } catch (RuntimeException | Error e) {
            failed.add("creaking " + e);
        }
    }

    // Bees leave the block at once, without an update.
    private void release() {
        Block at = world.getBlockAt(base[0] + 6, base[1], base[2] - 3);
        try {
            at.setType(Material.BEEHIVE);
            Beehive hive = (Beehive) at.getState();
            hive.addEntity(world.spawn(at.getLocation().add(0.5, 1, 0.5), Bee.class));
            same("update", true, hive.update());
            same("released", 1, ((Beehive) at.getState()).releaseEntities().size());
            same("left", 0, ((Beehive) at.getState()).getEntityCount());
        } catch (RuntimeException | Error e) {
            failed.add("release " + e);
        }
    }
}
