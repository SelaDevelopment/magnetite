package dev.magnetite.testplugin;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import java.util.function.Predicate;
import java.util.logging.Level;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.TreeType;
import org.bukkit.World;
import org.bukkit.WorldCreator;
import org.bukkit.WorldType;
import org.bukkit.block.Biome;
import org.bukkit.block.BlockState;
import org.bukkit.block.Chest;
import org.bukkit.block.TileState;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Zombie;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.world.ChunkPopulateEvent;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.BlockPopulator;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.generator.LimitedRegion;
import org.bukkit.generator.WorldInfo;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.RecipeChoice;
import org.bukkit.inventory.ShapelessRecipe;
import org.bukkit.inventory.SmithingTransformRecipe;
import org.bukkit.loot.LootTables;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;

/** Plugin chunk generators, a biome provider and a populator, behind mt genworlds. */
@SuppressWarnings("deprecation")
final class GeneratorChecks {

    private GeneratorChecks() {
    }

    /** Four flat layers from the modern noise step, a glowstone block from its populator. */
    static final class Flat extends ChunkGenerator {
        @Override
        public void generateNoise(WorldInfo info, Random random, int x, int z, ChunkData data) {
            int min = data.getMinHeight();
            data.setRegion(0, min, 0, 16, min + 1, 16, Material.BEDROCK);
            data.setRegion(0, min + 1, 0, 16, min + 3, 16, Material.DIRT);
            data.setRegion(0, min + 3, 0, 16, min + 4, 16, Material.GRASS_BLOCK);
        }

        @Override
        public List<BlockPopulator> getDefaultPopulators(World world) {
            return List.of(new Glowstone());
        }

        @Override
        public Location getFixedSpawnLocation(World world, Random random) {
            return new Location(world, 0.5, world.getMinHeight() + 4, 0.5);
        }
    }

    /** Puts one glowstone block on the flat layers of every chunk. */
    static final class Glowstone extends BlockPopulator {
        @Override
        public void populate(WorldInfo info, Random random, int x, int z, LimitedRegion region) {
            int y = region.getHighestBlockYAt(region.getCenterBlockX() + 8, region.getCenterBlockZ() + 8) + 1;
            region.setType(region.getCenterBlockX() + 8, y, region.getCenterBlockZ() + 8, Material.GLOWSTONE);
        }
    }

    /** A void world through the old whole chunk call, one gold block under the spawn. */
    static final class OldVoid extends ChunkGenerator {
        @Override
        public ChunkData generateChunkData(World world, Random random, int x, int z, BiomeGrid biome) {
            ChunkData data = createChunkData(world);
            if (x == 0 && z == 0) {
                data.setBlock(0, 64, 0, Material.GOLD_BLOCK);
            }
            return data;
        }
    }

    // First seed tried for a birch with a bee nest, which two in a thousand have.
    private static final long BEE_SEED = 0;

    /** Chunk the region checks work on in the vanilla world with populators. */
    static final int REGION_CHUNK = 40;

    // What the region populator did, set on a worldgen thread.
    static final Map<String, String> REGION = new ConcurrentHashMap<>();

    /** Uses the limited region of one chunk like a structure plugin would. */
    static final class RegionChecks extends BlockPopulator {
        @Override
        public void populate(WorldInfo info, Random random, int x, int z, LimitedRegion region) {
            if (x != REGION_CHUNK || z != REGION_CHUNK) {
                return;
            }
            int bx = region.getCenterBlockX();
            int bz = region.getCenterBlockZ();
            region.setType(bx + 2, 150, bz + 2, Material.CHEST);
            Chest chest = (Chest) region.getBlockState(bx + 2, 150, bz + 2);
            chest.setLootTable(LootTables.SIMPLE_DUNGEON.getLootTable());
            chest.update();
            Zombie guard = region.spawn(new Location(null, bx + 8.5, 151, bz + 8.5),
                    Zombie.class, zombie -> {
                        zombie.setCustomName("Gen Guard");
                        zombie.setRemoveWhenFarAway(false);
                        zombie.setAI(false);
                    });
            REGION.put("guard", guard.getType().name());
            region.setBiome(bx + 4, 100, bz + 4, Biome.DESERT);
            // The next block of the same quart cell gets a biome of its own.
            region.setBiome(bx + 5, 100, bz + 4, Biome.MUSHROOM_FIELDS);
            // Terrain differs per seed, so clear room for the tree first.
            for (int tx = bx + 9; tx <= bx + 15; tx++) {
                for (int tz = bz + 9; tz <= bz + 15; tz++) {
                    for (int ty = 161; ty <= 175; ty++) {
                        region.setType(tx, ty, tz, Material.AIR);
                    }
                }
            }
            region.setType(bx + 12, 160, bz + 12, Material.GRASS_BLOCK);
            boolean tree = region.generateTree(new Location(null, bx + 12, 161, bz + 12), random,
                    TreeType.TREE);
            REGION.put("tree", String.valueOf(tree));
            /** A consumer sees every tree block and may change it before it lands. */
            clear(region, bx + 9, bz + 1);
            region.setType(bx + 12, 160, bz + 4, Material.GRASS_BLOCK);
            Set<Material> seen = EnumSet.noneOf(Material.class);
            boolean consumed = region.generateTree(new Location(null, bx + 12, 161, bz + 4), random,
                    TreeType.TREE, (Consumer<BlockState>) state -> {
                        seen.add(state.getType());
                        if (state.getType() == Material.OAK_LOG) {
                            state.setType(Material.GOLD_BLOCK);
                        }
                    });
            REGION.put("consumer", consumed + " " + seen.contains(Material.OAK_LOG) + " "
                    + seen.contains(Material.OAK_LEAVES));
            // A predicate keeps only the blocks it accepts, here the leaves without the logs.
            clear(region, bx + 1, bz + 9);
            region.setType(bx + 4, 160, bz + 12, Material.GRASS_BLOCK);
            boolean kept = region.generateTree(new Location(null, bx + 4, 161, bz + 12), random,
                    TreeType.TREE, (Predicate<BlockState>) state ->
                            state.getType() != Material.OAK_LOG);
            REGION.put("predicate", String.valueOf(kept));
            REGION.put("tiles", String.valueOf(region.getTileEntities().stream()
                    .anyMatch(t -> t.getX() == bx + 2 && t.getY() == 150)));
            // Updates a populator asks for wait in the chunk until it ticks.
            region.setType(bx + 2, 155, bz + 6, Material.SAND);
            region.scheduleBlockUpdate(bx + 2, 155, bz + 6);
            region.setType(bx + 6, 155, bz + 2, Material.WATER);
            region.scheduleFluidUpdate(bx + 6, 155, bz + 2);
            bees(region, bx + 4, bz + 4);
        }
    }

    // Grows a birch whose nest has bees and marks the nest.
    private static void bees(LimitedRegion region, int x, int z) {
        clear(region, x - 3, z - 3);
        region.setType(x, 160, z, Material.GRASS_BLOCK);
        Location at = new Location(null, x, 161, z);
        for (long seed = BEE_SEED; seed < BEE_SEED + 5000; seed++) {
            boolean[] nest = new boolean[1];
            region.generateTree(at, new Random(seed), TreeType.TALL_BIRCH, (Predicate<BlockState>) state -> {
                nest[0] |= state.getType() == Material.BEE_NEST;
                return false;
            });
            if (!nest[0]) {
                continue;
            }
            REGION.put("bees grew", region.generateTree(at, new Random(seed), TreeType.TALL_BIRCH) + " " + seed);
            for (BlockState state : region.getTileEntities()) {
                if (state.getType() == Material.BEE_NEST && state instanceof TileState tile) {
                    tile.getPersistentDataContainer().set(new NamespacedKey("magnetitetest", "nest"),
                            PersistentDataType.STRING, "found");
                    tile.update();
                }
            }
            return;
        }
    }

    // Clears a seven by seven column from y 161 to 175 for a tree, terrain differs per seed.
    private static void clear(LimitedRegion region, int x0, int z0) {
        for (int tx = x0; tx < x0 + 7; tx++) {
            for (int tz = z0; tz < z0 + 7; tz++) {
                for (int ty = 161; ty <= 175; ty++) {
                    region.setType(tx, ty, tz, Material.AIR);
                }
            }
        }
    }

    /** The old whole chunk call, a gold block high up in every chunk generated after it was added. */
    static final class OldGold extends BlockPopulator {
        @Override
        public void populate(World world, Random random, Chunk chunk) {
            chunk.getBlock(1, 200, 1).setType(Material.GOLD_BLOCK);
        }
    }

    /** Counts populate events of the populator world. */
    static final class PopulateCounter implements Listener {
        final AtomicInteger count = new AtomicInteger();

        @EventHandler
        public void onPopulate(ChunkPopulateEvent event) {
            if (event.getWorld().getName().equals("pgenpop")) {
                count.incrementAndGet();
            }
        }
    }

    /** Asks only for the vanilla noise step, which a flat world fills with its layers. */
    static final class FlatNoise extends ChunkGenerator {
        @Override
        public boolean shouldGenerateNoise() {
            return true;
        }
    }

    // Populators on a vanilla world, the old populate call and its event, a flat base and recipes.
    private static void more(JavaPlugin plugin, List<String> out) {
        PopulateCounter counter = new PopulateCounter();
        plugin.getServer().getPluginManager().registerEvents(counter, plugin);
        World pop = new WorldCreator("pgenpop").seed(1L).createWorld();
        if (pop != null) {
            pop.getPopulators().add(new RegionChecks());
            pop.getPopulators().add(new OldGold());
            int bx = REGION_CHUNK * 16;
            out.add("pop chest " + pop.getBlockAt(bx + 2, 150, bx + 2).getType());
            out.add("pop gold " + pop.getBlockAt(bx + 1, 200, bx + 1).getType());
            out.add("pop log " + pop.getBlockAt(bx + 12, 161, bx + 12).getType());
            out.add("pop tree " + REGION.get("tree"));
            out.add("pop consumer " + REGION.get("consumer"));
            out.add("pop consumer log " + pop.getBlockAt(bx + 12, 161, bx + 4).getType());
            out.add("pop predicate " + REGION.get("predicate"));
            int leaves = 0;
            for (int tx = bx + 1; tx < bx + 8; tx++) {
                for (int tz = bx + 9; tz < bx + 16; tz++) {
                    for (int ty = 161; ty <= 175; ty++) {
                        if (pop.getBlockAt(tx, ty, tz).getType() == Material.OAK_LEAVES) {
                            leaves++;
                        }
                    }
                }
            }
            out.add("pop predicate log " + pop.getBlockAt(bx + 4, 161, bx + 12).getType() + " " + (leaves > 0));
            out.add("pop tiles " + REGION.get("tiles"));
            out.add("pop guard " + REGION.get("guard"));
            out.add("pop bees " + REGION.get("bees grew"));
            out.add("pop events " + (counter.count.get() > 0));
            out.add("pop raids " + pop.getRaids().size());
        }
        World flatBase = new WorldCreator("pgenflatbase").type(WorldType.FLAT).generator(new FlatNoise())
                .createWorld();
        if (flatBase != null) {
            int min = flatBase.getMinHeight();
            out.add("flatbase bottom " + flatBase.getBlockAt(5, min, 5).getType());
            out.add("flatbase top " + flatBase.getBlockAt(5, min + 3, 5).getType());
            out.add("flatbase air " + flatBase.getBlockAt(5, 30, 5).getType());
        }
        NamespacedKey key = new NamespacedKey(plugin, "named_stick");
        RecipeChoice named = RecipeChoice.predicateChoice(
                item -> item.hasItemMeta() && item.getItemMeta().hasDisplayName(),
                new ItemStack(Material.STICK));
        ShapelessRecipe recipe = new ShapelessRecipe(key,
                new ItemStack(Material.DIAMOND));
        recipe.addIngredient(named);
        out.add("predicate added " + Bukkit.addRecipe(recipe));
        if (Bukkit.getRecipe(key) instanceof ShapelessRecipe back) {
            out.add("predicate back " + (back.getChoiceList().get(0)
                    instanceof RecipeChoice.PredicateChoice));
        }
        NamespacedKey smith = new NamespacedKey(plugin, "plain_smith");
        Bukkit.addRecipe(new SmithingTransformRecipe(smith,
                new ItemStack(Material.NETHERITE_HOE),
                new RecipeChoice.MaterialChoice(Material.NETHERITE_UPGRADE_SMITHING_TEMPLATE),
                new RecipeChoice.MaterialChoice(Material.GOLDEN_HOE),
                new RecipeChoice.MaterialChoice(Material.NETHERITE_INGOT), false));
        if (Bukkit.getRecipe(smith) instanceof SmithingTransformRecipe back) {
            out.add("smith copy " + back.willCopyDataComponents());
        }
    }

    /** Desert everywhere. */
    static final class Desert extends BiomeProvider {
        @Override
        public Biome getBiome(WorldInfo info, int x, int y, int z) {
            return Biome.DESERT;
        }

        @Override
        public List<Biome> getBiomes(WorldInfo info) {
            return List.of(Biome.DESERT);
        }
    }

    /** The generator of an id, for getDefaultWorldGenerator. */
    static ChunkGenerator generator(String id) {
        if ("flat".equals(id)) {
            return new Flat();
        }
        if ("void".equals(id)) {
            return new OldVoid();
        }
        return null;
    }

    /** The biome provider of an id, for getDefaultBiomeProvider. */
    static BiomeProvider biomes(String id) {
        return "desert".equals(id) ? new Desert() : null;
    }

    /** Creates or loads generator worlds by id like world managers, results go to genworlds.txt. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        List<String> out = new ArrayList<>();
        World flat = new WorldCreator("pgenflat").generator("MagnetiteTest:flat")
                .biomeProvider("MagnetiteTest:desert").createWorld();
        World old = new WorldCreator("pgenold").generator("MagnetiteTest:void").createWorld();
        if (flat == null || old == null) {
            out.add("created false");
        } else {
            int min = flat.getMinHeight();
            out.add("created true");
            out.add("generator " + (flat.getGenerator() instanceof Flat));
            out.add("provider " + (flat.getBiomeProvider() instanceof Desert));
            out.add("populators " + flat.getPopulators().size());
            Location spawn = flat.getSpawnLocation();
            out.add("flat spawn " + spawn.getBlockX() + " " + spawn.getBlockY() + " " + spawn.getBlockZ());
            out.add("flat bedrock " + flat.getBlockAt(3, min, 3).getType());
            out.add("flat grass " + flat.getBlockAt(40, min + 3, -7).getType());
            out.add("flat above " + flat.getBlockAt(3, min + 5, 3).getType());
            out.add("flat glowstone " + flat.getBlockAt(8, min + 4, 8).getType());
            out.add("flat far " + flat.getBlockAt(1000, min, 1000).getType());
            out.add("old spawn " + old.getSpawnLocation().getBlockY());
            out.add("old gold " + old.getBlockAt(0, 64, 0).getType());
            out.add("old air " + old.getBlockAt(0, 63, 0).getType());
        }
        try {
            more(plugin, out);
        } catch (RuntimeException e) {
            plugin.getLogger().log(Level.SEVERE, "genworlds failed", e);
            out.add("failed " + e);
        }
        try {
            File dir = plugin.getDataFolder();
            dir.mkdirs();
            Files.write(new File(dir, "genworlds.txt").toPath(), out, StandardCharsets.UTF_8);
        } catch (IOException e) {
            plugin.getLogger().warning("Could not write genworlds.txt " + e);
        }
        sender.sendMessage("genworlds " + String.join(", ", out));
    }
}
