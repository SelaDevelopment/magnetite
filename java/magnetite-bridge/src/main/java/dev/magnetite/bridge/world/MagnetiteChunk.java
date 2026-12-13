package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractChunk;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Random;
import java.util.function.Predicate;
import org.bukkit.ChunkSnapshot;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.block.Biome;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.generator.structure.GeneratedStructure;
import org.bukkit.generator.structure.Structure;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.plugin.Plugin;

/** A chunk handle, with blocks, entities, loading and tickets going through the world and Rust. */
public final class MagnetiteChunk extends AbstractChunk {

    private final MagnetiteWorld world;
    private final int x;
    private final int z;

    /** Creates a handle. */
    public MagnetiteChunk(MagnetiteWorld world, int x, int z) {
        this.world = world;
        this.x = x;
        this.z = z;
    }

    @Override
    public int getX() {
        return x;
    }

    @Override
    public int getZ() {
        return z;
    }

    @Override
    public World getWorld() {
        return world;
    }

    @Override
    public Block getBlock(int blockX, int blockY, int blockZ) {
        return world.getBlockAt((x << 4) | (blockX & 15), blockY, (z << 4) | (blockZ & 15));
    }

    @Override
    public boolean isLoaded() {
        return world.isChunkLoaded(x, z);
    }

    // Like CraftChunk, the generated structures of the world that reach this chunk.

    @Override
    public Collection<GeneratedStructure> getStructures() {
        return world.getStructures(x, z);
    }

    @Override
    public Collection<GeneratedStructure> getStructures(
            Structure structure) {
        return world.getStructures(x, z, structure);
    }

    @Override
    public boolean isEntitiesLoaded() {
        return isLoaded();
    }

    @Override
    public boolean isGenerated() {
        return world.isChunkGenerated(x, z);
    }

    @Override
    public boolean load() {
        return world.loadChunk(x, z, true);
    }

    @Override
    public boolean load(boolean generate) {
        return world.loadChunk(x, z, generate);
    }

    @Override
    public boolean unload() {
        return world.unloadChunk(x, z, true);
    }

    @Override
    public boolean unload(boolean save) {
        return world.unloadChunk(x, z, save);
    }

    @Override
    public boolean isForceLoaded() {
        return world.isChunkForceLoaded(x, z);
    }

    @Override
    public void setForceLoaded(boolean forced) {
        world.setChunkForceLoaded(x, z, forced);
    }

    @Override
    public boolean addPluginChunkTicket(Plugin plugin) {
        return world.addPluginChunkTicket(x, z, plugin);
    }

    @Override
    public boolean removePluginChunkTicket(Plugin plugin) {
        return world.removePluginChunkTicket(x, z, plugin);
    }

    @Override
    public Collection<Plugin> getPluginChunkTickets() {
        return world.getPluginChunkTickets(x, z);
    }

    // Saved chunk fields, the inhabited time and the plugin data Paper keeps as ChunkBukkitValues.

    @Override
    public long getInhabitedTime() {
        HostCall.Result r = LevelCalls.chunk(world, LevelCalls.C_INHABITED, x, z, null);
        return r.ok() ? r.reader().i64() : 0;
    }

    @Override
    public void setInhabitedTime(long ticks) {
        if (ticks < 0) {
            throw new IllegalArgumentException("ticks cannot be negative");
        }
        LevelCalls.chunk(world, LevelCalls.C_SET_INHABITED, x, z, new Wire.Writer().i64(ticks));
    }

    // The container reads the saved data once and writes it all back on each change.
    @Override
    @SuppressWarnings("unchecked")
    public PersistentDataContainer getPersistentDataContainer() {
        HostCall.Result r = LevelCalls.chunk(world, LevelCalls.C_VALUES, x, z, null);
        Map<String, Object> saved = r.ok() ? Nbt.decodeCompound(r.reader().bytes()) : Nbt.compound();
        MagnetitePersistentDataContainer pdc = MagnetitePersistentDataContainer.fromNbt(saved);
        pdc.onChange(() -> LevelCalls.chunk(world, LevelCalls.C_SET_VALUES, x, z,
                new Wire.Writer().bytes(Nbt.encode(pdc.toNbt()))));
        return pdc;
    }

    // Like vanilla, one chunk in ten of a seed lets slimes spawn underground.
    @Override
    public boolean isSlimeChunk() {
        long seed = world.getSeed() + (long) (x * x * 4987142) + (long) (x * 5947611) + (long) (z * z) * 4392871L
                + (long) (z * 389711) ^ 987234911L;
        return new Random(seed).nextInt(10) == 0;
    }

    @Override
    public LoadLevel getLoadLevel() {
        HostCall.Result r = LevelCalls.chunk(world, LevelCalls.C_LOAD_LEVEL, x, z, null);
        int level = r.ok() ? r.reader().i32() : 0;
        return switch (level) {
            case 1 -> LoadLevel.BORDER;
            case 2 -> LoadLevel.TICKING;
            case 3 -> LoadLevel.ENTITY_TICKING;
            default -> LoadLevel.UNLOADED;
        };
    }

    @Override
    public Entity[] getEntities() {
        List<Entity> out = new ArrayList<>();
        for (Entity entity : world.getEntities()) {
            Location at = entity.getLocation();
            if (at.getBlockX() >> 4 == x && at.getBlockZ() >> 4 == z) {
                out.add(entity);
            }
        }
        return out.toArray(new Entity[0]);
    }

    @Override
    public BlockState[] getTileEntities(boolean useSnapshot) {
        return getTileEntities(block -> true, useSnapshot).toArray(new BlockState[0]);
    }

    // Every state carries the full block entity data read with the list.
    @Override
    public Collection<BlockState> getTileEntities(Predicate<? super Block> blockPredicate, boolean useSnapshot) {
        List<BlockState> out = new ArrayList<>();
        for (WorldData.Tile tile : WorldData.blockEntities(world, x, z)) {
            MagnetiteBlock block = new MagnetiteBlock(world, tile.x(), tile.y(), tile.z());
            if (blockPredicate.test(block)) {
                out.add(MagnetiteBlockState.of(block, tile));
            }
        }
        return out;
    }

    @Override
    public ChunkSnapshot getChunkSnapshot(boolean includeMaxblocky, boolean includeBiome,
            boolean includeBiomeTempRain, boolean includeLightData) {
        return MagnetiteChunkSnapshot.of(world, x, z, includeMaxblocky, includeBiome || includeBiomeTempRain,
                includeLightData);
    }

    @Override
    public boolean contains(BlockData block) {
        return MagnetiteChunkSnapshot.of(world, x, z, false, false, false).contains(block);
    }

    @Override
    public boolean contains(Biome biome) {
        return MagnetiteChunkSnapshot.of(world, x, z, false, true, false).contains(biome);
    }

    @Override
    public Collection<Player> getPlayersSeeingChunk() {
        List<Player> out = new ArrayList<>();
        int range = world.getViewDistance();
        for (Player player : world.getPlayers()) {
            Location at = player.getLocation();
            if (Math.abs((at.getBlockX() >> 4) - x) <= range && Math.abs((at.getBlockZ() >> 4) - z) <= range) {
                out.add(player);
            }
        }
        return out;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetiteChunk other && other.world == world && other.x == x && other.z == z;
    }

    @Override
    public int hashCode() {
        return Objects.hash(world, x, z);
    }

    @Override
    public String toString() {
        return "MagnetiteChunk{x=" + x + ", z=" + z + "}";
    }
}
