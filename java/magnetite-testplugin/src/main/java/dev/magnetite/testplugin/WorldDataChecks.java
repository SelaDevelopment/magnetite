package dev.magnetite.testplugin;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.logging.Level;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.ChunkSnapshot;
import org.bukkit.HeightMap;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.block.Biome;
import org.bukkit.block.BlockState;
import org.bukkit.block.Chest;
import org.bukkit.block.CreatureSpawner;
import org.bukkit.block.TileState;
import org.bukkit.block.spawner.SpawnRule;
import org.bukkit.block.spawner.SpawnerEntry;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.Monster;
import org.bukkit.inventory.ItemStack;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;

/** Biomes, light, heightmaps, snapshots and block entity states through the Bukkit API. */
@SuppressWarnings("deprecation")
final class WorldDataChecks {

    private WorldDataChecks() {
    }

    /** Reads and writes the world, then reads the writes back after ten ticks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        List<String> out = new ArrayList<>();
        World world = Bukkit.getWorlds().get(0);
        NamespacedKey key = new NamespacedKey(plugin, "mark");
        try {
            out.add("biome before " + world.getBiome(20, -60, 20).getKey().getKey());
            world.setBiome(20, -60, 20, Biome.DESERT);
            out.add("torch light " + world.getBlockAt(12, -60, 12).getLightFromBlocks());
            out.add("sky light " + world.getBlockAt(12, 100, 12).getLightFromSky());
            out.add("ground light " + world.getBlockAt(12, -62, 12).getLightFromSky());
            out.add("highest " + world.getHighestBlockYAt(5, 5));
            out.add("torch surface " + world.getHighestBlockYAt(12, 12, HeightMap.WORLD_SURFACE));
            out.add("torch motion " + world.getHighestBlockYAt(12, 12, HeightMap.MOTION_BLOCKING));
            Chunk chunk = world.getChunkAt(0, 0);
            BlockState chest = null;
            for (BlockState state : chunk.getTileEntities()) {
                if (state.getX() == 8 && state.getY() == -60 && state.getZ() == 8) {
                    chest = state;
                }
            }
            out.add("tiles chest " + (chest instanceof Chest));
            if (chest instanceof TileState tile) {
                tile.getPersistentDataContainer().set(key, PersistentDataType.STRING, "hi");
                out.add("pdc update " + tile.update(true, false));
                out.add("copy placed " + chest.copy(new Location(world, 8, -60, 10)).update(true, false));
            }
            ChunkSnapshot snap = chunk.getChunkSnapshot(true, true, false);
            out.add("snap ground " + snap.getBlockType(0, -61, 0));
            out.add("snap top " + snap.getHighestBlockYAt(0, 0));
            out.add("snap biome " + snap.getBiome(0, -61, 0).getKey().getKey());
            out.add("snap sky " + snap.getBlockSkyLight(0, -60, 0));
            out.add("snap torch " + snap.getBlockEmittedLight(12, -60, 12));
            out.add("snap empty " + snap.isSectionEmpty(10));
            spawners(world, out);
            for (Entity entity : chunk.getEntities()) {
                if ("Copyme".equals(entity.getCustomName())) {
                    EntitySnapshot copy = entity.createSnapshot();
                    out.add("snapshot name " + (copy != null && copy.getAsString().contains("Copyme")));
                    out.add("copy pig " + entity.copy(new Location(world, 4.5, -60, 6.5)).getType());
                }
            }
        } catch (RuntimeException e) {
            plugin.getLogger().log(Level.SEVERE, "worlddata failed", e);
            out.add("failed " + e);
        }
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            try {
                out.add("biome after " + world.getBiome(20, -60, 20).getKey().getKey());
                BlockState copied = world.getBlockAt(8, -60, 10).getState();
                if (copied instanceof Chest c) {
                    ItemStack first = c.getBlockInventory().getItem(0);
                    out.add("copied items " + (first == null ? "none" : first.getType() + " " + first.getAmount()));
                }
                if (world.getBlockAt(8, -60, 8).getState() instanceof TileState tile) {
                    out.add("pdc " + tile.getPersistentDataContainer().get(key, PersistentDataType.STRING));
                }
                if (world.getBlockAt(2, -60, 14).getState() instanceof CreatureSpawner s) {
                    List<SpawnerEntry> entries = s.getPotentialSpawns();
                    out.add("spawner potentials after " + entries.size());
                    SpawnerEntry added = entries.getLast();
                    out.add("spawner added " + added.getSnapshot().getEntityType() + " " + added.getSpawnWeight() + " "
                            + (added.getSpawnRule() == null ? "none" : added.getSpawnRule().getMaxBlockLight()));
                    out.add("spawner delay kept " + (s.getDelay() >= 100 && s.getDelay() < 120));
                }
                if (world.getBlockAt(4, -60, 14).getState() instanceof CreatureSpawner s) {
                    EntitySnapshot item = s.getSpawnedEntity();
                    out.add("spawner item " + (item == null ? "none" : item.getEntityType() + " "
                            + item.getAsString().contains("minecraft:diamond")));
                }
                int pigs = 0;
                int monsters = 0;
                for (Entity entity : world.getEntities()) {
                    if ("Copyme".equals(entity.getCustomName())) {
                        pigs++;
                    }
                    if (entity instanceof Monster) {
                        monsters++;
                    }
                }
                out.add("pigs " + pigs);
                out.add("monsters " + monsters);
            } catch (RuntimeException e) {
                plugin.getLogger().log(Level.SEVERE, "worlddata failed", e);
                out.add("failed " + e);
            }
            try {
                File dir = plugin.getDataFolder();
                dir.mkdirs();
                Files.write(new File(dir, "worlddata.txt").toPath(), out, StandardCharsets.UTF_8);
            } catch (IOException e) {
                plugin.getLogger().warning("Could not write worlddata.txt " + e);
            }
            sender.sendMessage("worlddata " + String.join(", ", out));
        }, 10L);
    }

    // The CreatureSpawner state of the zombie spawner and the plain one, changed and updated.
    private static void spawners(World world, List<String> out) {
        if (!(world.getBlockAt(2, -60, 14).getState() instanceof CreatureSpawner s)) {
            out.add("spawner missing");
            return;
        }
        out.add("spawner type " + s.getSpawnedType());
        EntitySnapshot next = s.getSpawnedEntity();
        out.add("spawner entity " + (next == null ? "none" : next.getEntityType()));
        out.add("spawner potentials " + s.getPotentialSpawns().size());
        out.add("spawner active " + s.isActivated());
        if (next != null) {
            s.addPotentialSpawn(next, 5, new SpawnRule(0, 7, 0, 15));
        }
        s.setMinSpawnDelay(100);
        s.setMaxSpawnDelay(120);
        s.resetTimer();
        out.add("spawner reset " + (s.getDelay() >= 100 && s.getDelay() < 120));
        out.add("spawner update " + s.update(true, false));
        if (world.getBlockAt(4, -60, 14).getState() instanceof CreatureSpawner plain) {
            plain.setSpawnedItem(new ItemStack(Material.DIAMOND, 3));
            out.add("spawner item update " + plain.update(true, false));
        }
    }
}
