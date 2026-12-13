package dev.magnetite.testplugin;

import io.papermc.paper.entity.poi.PoiType;
import io.papermc.paper.raytracing.RayTraceTarget;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.world.WorldClock;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Random;
import java.util.function.Predicate;
import java.util.logging.Level;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.ChunkSnapshot;
import org.bukkit.Effect;
import org.bukkit.FeatureFlag;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.TreeType;
import org.bukkit.World;
import org.bukkit.block.Biome;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.block.BlockType;
import org.bukkit.block.data.Ageable;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Arrow;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.util.BiomeSearchResult;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;

/** The general World, Block, Chunk and BlockType API behind mt worldapi. */
@SuppressWarnings({"deprecation", "removal"})
final class WorldApiChecks {

    private WorldApiChecks() {
    }

    private static String f(double v) {
        return String.format(Locale.ROOT, "%.2f", v);
    }

    /** Calls the API, reads the changes back after ten ticks and writes worldapi.txt. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        List<String> out = new ArrayList<>();
        World world = Bukkit.getWorlds().get(0);
        NamespacedKey key = new NamespacedKey(plugin, "chunkmark");
        Chunk chunk = world.getChunkAt(2, 2);
        try {
            BlockType stone = BlockType.STONE;
            out.add("facts stone " + stone.getHardness() + " " + stone.getBlastResistance() + " "
                    + f(stone.getSlipperiness()) + " " + stone.getInstrument());
            out.add("facts ice " + f(BlockType.ICE.getSlipperiness()));
            out.add("facts planks " + BlockType.OAK_PLANKS.isFlammable() + " " + BlockType.OAK_PLANKS.isBurnable());
            out.add("facts sand " + BlockType.SAND.hasGravity() + " " + BlockType.STONE.hasGravity());
            out.add("facts chest " + BlockType.CHEST.isInteractable() + " " + BlockType.DIRT.isInteractable());
            out.add("facts bedrock " + BlockType.BEDROCK.getHardness());

            Block powered = world.getBlockAt(40, -60, 40);
            out.add("power " + powered.isBlockPowered() + " " + powered.isBlockIndirectlyPowered() + " "
                    + powered.getBlockPower() + " " + powered.getBlockPower(BlockFace.EAST));
            out.add("canplace " + world.getBlockAt(40, -59, 40).canPlace(Material.TORCH.createBlockData()) + " "
                    + world.getBlockAt(45, -50, 45).canPlace(Material.TORCH.createBlockData()));
            out.add("tool " + powered.isPreferredTool(new ItemStack(Material.WOODEN_PICKAXE)) + " "
                    + powered.isPreferredTool(new ItemStack(Material.STICK)));
            out.add("validtool " + powered.isValidTool(new ItemStack(Material.STICK)) + " "
                    + powered.isValidTool(new ItemStack(Material.WOODEN_PICKAXE)) + " " + powered.getDrops().size());
            out.add("suffocating " + powered.isSuffocating() + " " + world.getBlockAt(45, -50, 45).isSuffocating());
            out.add("push " + world.getBlockAt(70, -60, 70).getPistonMoveReaction());
            out.add("climate " + f(powered.getTemperature()) + " " + f(powered.getHumidity()) + " "
                    + powered.getComputedBiome().getKey().getKey());
            Player player = Bukkit.getOnlinePlayers().iterator().next();
            Block ground = player.getLocation().getBlock().getRelative(BlockFace.DOWN);
            out.add("breakspeed " + ground.getType() + " " + (ground.getBreakSpeed(player) > 0));

            Block wheat = world.getBlockAt(50, -60, 50);
            out.add("bonemeal " + wheat.applyBoneMeal(BlockFace.UP) + " "
                    + (((Ageable) wheat.getBlockData()).getAge() > 0));
            out.add("explode " + world.createExplosion(new Location(world, 60.5, -59.5, 60.5), 2f, false, true));
            Entity bolt = world.strikeLightningEffect(new Location(world, 44.5, -60, 44.5));
            out.add("lightning " + bolt.getType());
            out.add("falling " + world.spawnFallingBlock(new Location(world, 46.5, -50, 46.5),
                    Material.SAND.createBlockData()).getType());
            Arrow arrow = world.spawnArrow(new Location(world, 47.5, -55, 47.5), new Vector(0, 1, 0), 1.5f, 0f,
                    Arrow.class);
            out.add("arrow " + arrow.getType());
            world.playEffect(player.getLocation(), Effect.BONE_MEAL_USE, 7);
            world.playEffect(player.getLocation(), Effect.STEP_SOUND, Material.STONE.createBlockData(), 32);
            out.add("effects sent");

            world.setChunkForceLoaded(9, 9, true);
            out.add("forced " + world.isChunkForceLoaded(9, 9) + " " + world.getForceLoadedChunks().size());
            out.add("tickets " + world.addPluginChunkTicket(12, 12, plugin) + " "
                    + world.addPluginChunkTicket(12, 12, plugin) + " "
                    + world.getPluginChunkTickets(12, 12).contains(plugin) + " "
                    + world.getPluginChunkTickets().getOrDefault(plugin, List.of()).size());
            out.add("ticket chunk " + world.getChunkAt(13, 13).getPluginChunkTickets().isEmpty() + " "
                    + world.getChunkAt(12, 12).removePluginChunkTicket(plugin));

            chunk.getPersistentDataContainer().set(key, PersistentDataType.STRING, "chunky");
            chunk.setInhabitedTime(4321);
            out.add("loadlevel " + player.getLocation().getChunk().getLoadLevel());
            StringBuilder slime = new StringBuilder("slime");
            for (int x = 0; x < 16; x++) {
                for (int z = 0; z < 16; z++) {
                    if (world.getChunkAt(x, z).isSlimeChunk()) {
                        slime.append(' ').append(x).append(',').append(z);
                    }
                }
            }
            out.add(slime.toString());
            out.add("load " + world.loadChunk(30, 30, true) + " " + world.isChunkLoaded(30, 30) + " "
                    + world.unloadChunk(30, 30) + " " + world.isChunkLoaded(30, 30));

            BiomeSearchResult found = world.locateNearestBiome(new Location(world, 5, -60, 5), 64,
                    Biome.PLAINS);
            out.add("biome " + (found == null ? "none" : found.getBiome().getKey().getKey()) + " "
                    + (world.locateNearestBiome(new Location(world, 5, -60, 5), 64, Biome.DESERT) == null));

            world.setSpawnLimit(SpawnCategory.MONSTER, 0);
            world.setTicksPerSpawns(SpawnCategory.ANIMAL, 20);
            out.add("spawnlimit " + world.getSpawnLimit(SpawnCategory.MONSTER) + " "
                    + world.getTicksPerSpawns(SpawnCategory.ANIMAL) + " " + world.getSpawnLimit(SpawnCategory.AMBIENT));
            world.setSpawnLimit(SpawnCategory.MONSTER, -1);
            out.add("spawnreset " + world.getSpawnLimit(SpawnCategory.MONSTER));
            world.setAllowMonsterSpawning(false);
            out.add("monsters " + world.getAllowMonsters() + " " + world.getAllowAnimals());
            world.setAllowMonsterSpawning(true);

            boolean hardcore = world.isHardcore();
            world.setHardcore(!hardcore);
            out.add("hardcore " + (world.isHardcore() != hardcore));
            world.setHardcore(hardcore);
            world.save();
            out.add("save ok");
            out.add("intersecting " + world.getIntersectingChunks(new BoundingBox(0, 0, 0, 20, 5, 5)).size());
            out.add("features " + world.getFeatureFlags().contains(FeatureFlag.VANILLA));
            out.add("fluid " + world.getFluidData(40, -60, 40).getFluidType().getKey().getKey());
            BlockState state = powered.getState();
            out.add("state " + state.isCollidable() + " " + state.isSuffocating() + " " + state.getDrops().size());
        } catch (RuntimeException e) {
            plugin.getLogger().log(Level.SEVERE, "worldapi failed", e);
            out.add("failed " + e);
        }
        more(world, out);
        Bukkit.getScheduler().runTaskLater(plugin, () -> later(plugin, sender, world, key, out), 10L);
    }

    // Trees, lightning targets, points of interest, clocks, ray traces and chunk states.
    private static void more(World world, List<String> out) {
        try {
            boolean grew = world.generateTree(new Location(world, 80, -60, 80), new Random(1),
                    TreeType.TREE);
            out.add("tree " + grew + " " + world.getBlockAt(80, -60, 80).getType());
            List<String> offered = new ArrayList<>();
            boolean filtered = world.generateTree(new Location(world, 90, -60, 90), new Random(1),
                    TreeType.TREE, (Predicate<BlockState>) st -> {
                        offered.add(st.getType().name());
                        return false;
                    });
            out.add("tree filtered " + filtered + " " + offered.contains("OAK_LOG") + " "
                    + world.getBlockAt(90, -60, 90).getType());
            Location rod = world.findLightningRod(new Location(world, 70, -60, 70));
            out.add("rod " + (rod == null ? "none" : rod.getBlockX() + " " + rod.getBlockY() + " " + rod.getBlockZ()));
            Location target = world.findLightningTarget(new Location(world, 300, -60, 300));
            out.add("target " + (target == null ? "none" : target.getBlockY()));
            PoiType rodType = RegistryAccess.registryAccess()
                    .getRegistry(RegistryKey.POINT_OF_INTEREST_TYPE)
                    .get(NamespacedKey.minecraft("lightning_rod"));
            Location poi = rodType == null ? null : world.locateNearestPoi(new Location(world, 70, -60, 70), rodType, 32);
            out.add("poi " + (poi == null ? "none" : poi.getBlockX() + " " + poi.getBlockY() + " " + poi.getBlockZ()));
            out.add("poi all " + world.locateAllPoiInRange(new Location(world, 70, -60, 70), t -> true, 32).size());
        } catch (RuntimeException e) {
            out.add("failed trees " + e);
        }
        try {
            world.setThunderDuration(1234);
            world.setClearWeatherDuration(4321);
            world.setWeatherDuration(777);
            out.add("weather times " + world.getClearWeatherDuration() + " " + world.getWeatherDuration() + " "
                    + world.getThunderDuration());
            world.setThundering(true);
            out.add("weather thunder " + world.isThundering() + " " + world.getThunderDuration() + " "
                    + world.getClearWeatherDuration());
            world.setThundering(false);
            world.setClearWeatherDuration(0);
        } catch (RuntimeException e) {
            out.add("failed weather " + e);
        }
        try {
            WorldClock clock = world.getDefaultClock();
            world.setClockRate(clock, 2f);
            out.add("clock " + world.getClockRate(clock) + " " + world.isClockPaused(clock));
            world.setClockRate(clock, 1f);
        } catch (RuntimeException e) {
            out.add("failed clock " + e);
        }
        try {
            out.add("generation " + world.getChunkGenerationState(2, 2) + " "
                    + world.getChunkGenerationState(5000, 5000));
            ChunkSnapshot empty = world.getEmptyChunkSnapshot(0, 0, true, false);
            out.add("empty " + empty.getBlockType(0, 0, 0) + " " + empty.getBlockSkyLight(0, 0, 0) + " "
                    + empty.getBiome(0, 0, 0).getKey().getKey());
            RayTraceResult hit = world.rayTrace(b -> b.start(new Location(world, 40.5, -55, 40.5))
                    .direction(new Vector(0, -1, 0)).maxDistance(10)
                    .targets(RayTraceTarget.BLOCK));
            out.add("raytrace " + (hit == null || hit.getHitBlock() == null ? "none" : hit.getHitBlock().getType()));
        } catch (RuntimeException e) {
            out.add("failed chunks " + e);
        }
    }

    // Reads back what the first pass wrote, then writes worldapi.txt and answers the sender.
    private static void later(JavaPlugin plugin, CommandSender sender, World world, NamespacedKey key,
            List<String> out) {
        try {
            out.add("chunk pdc " + world.getChunkAt(2, 2).getPersistentDataContainer().get(key,
                    PersistentDataType.STRING));
            // The chunk is near the player, so like vanilla it keeps counting from the set time.
            long inhabited = world.getChunkAt(2, 2).getInhabitedTime();
            out.add("inhabited " + (inhabited >= 4321 && inhabited < 4400));
            out.add("exploded " + world.getBlockAt(60, -60, 60).getType());
            world.setChunkForceLoaded(9, 9, false);
            out.add("unforced " + world.isChunkForceLoaded(9, 9));
        } catch (RuntimeException e) {
            plugin.getLogger().log(Level.SEVERE, "worldapi failed", e);
            out.add("failed " + e);
        }
        try {
            File dir = plugin.getDataFolder();
            dir.mkdirs();
            Files.write(new File(dir, "worldapi.txt").toPath(), out, StandardCharsets.UTF_8);
        } catch (IOException e) {
            plugin.getLogger().warning("Could not write worldapi.txt " + e);
        }
        sender.sendMessage("worldapi " + String.join(", ", out));
    }
}
