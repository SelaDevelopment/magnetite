package dev.magnetite.bridge.generator;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.BiomeRuns;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Random;
import org.bukkit.HeightMap;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.TreeType;
import org.bukkit.World;
import org.bukkit.block.Biome;
import org.bukkit.block.BlockState;
import org.bukkit.block.Chest;
import org.bukkit.block.CreatureSpawner;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Zombie;
import org.bukkit.generator.BiomeParameterPoint;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.BlockPopulator;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.generator.LimitedRegion;
import org.bukkit.generator.WorldInfo;
import org.bukkit.loot.LootTable;
import org.bukkit.persistence.PersistentDataType;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Test;

/** Runs small plugin generators the way the worldgen upcall does, without Rust. */
@SuppressWarnings({"deprecation", "removal"})
class GeneratorTest {

    private static final int MIN_Y = -64;
    private static final int MAX_Y = 320;
    private static final int HEIGHT = MAX_Y - MIN_Y;
    private static final int QUARTS = HEIGHT / 4 * 16;
    private static final int BLOCKS_HIGH = HEIGHT * 256;

    /** Material ordinal plus one as the state, air as zero. */
    private static final BlockMapper BLOCKS = new BlockMapper() {
        @Override
        public int state(Material material) {
            if (material == Material.DIAMOND_SWORD) {
                return -1;
            }
            return material == Material.AIR ? 0 : material.ordinal() + 1;
        }

        @Override
        public int state(BlockData data) {
            throw new UnsupportedOperationException("no block data in tests");
        }

        @Override
        public Material material(int state) {
            return state <= 0 ? Material.AIR : Material.values()[state - 1];
        }

        @Override
        public BlockData data(int state) {
            throw new UnsupportedOperationException("no block data in tests");
        }

        @Override
        public boolean solid(int state) {
            return state != 0 && material(state) != Material.WATER;
        }

        @Override
        public boolean counts(HeightMap map, int state) {
            return map == HeightMap.OCEAN_FLOOR || map == HeightMap.OCEAN_FLOOR_WG ? solid(state) : state != 0;
        }

        @Override
        public @Nullable String tileKind(int state) {
            Material m = material(state);
            return switch (m) {
                case CHEST -> "minecraft:chest";
                case SPAWNER -> "minecraft:mob_spawner";
                default -> null;
            };
        }
    };

    private static final Biome PLAINS = biome("plains");
    private static final Biome DESERT = biome("desert");
    private static final Biome OCEAN = biome("ocean");
    private static final List<Biome> ALL = List.of(PLAINS, DESERT, OCEAN);

    private static final BiomeMapper BIOMES = new BiomeMapper() {
        @Override
        public int id(Biome biome) {
            return ALL.indexOf(biome);
        }

        @Override
        public @Nullable Biome biome(int id) {
            return id >= 0 && id < ALL.size() ? ALL.get(id) : null;
        }

        @Override
        public int count() {
            return ALL.size();
        }
    };

    private static final WorldInfo INFO = new CreatorInfo("gen", new NamespacedKey("test", "gen"),
            World.Environment.NORMAL, 42);

    private static Biome biome(String name) {
        NamespacedKey key = NamespacedKey.minecraft(name);
        return (Biome) Proxy.newProxyInstance(Biome.class.getClassLoader(), new Class<?>[] {Biome.class},
                (proxy, method, args) -> switch (method.getName()) {
                    case "getKey", "key" -> key;
                    case "toString" -> name;
                    case "hashCode" -> name.hashCode();
                    case "equals" -> proxy == args[0];
                    default -> throw new UnsupportedOperationException(method.getName());
                });
    }

    // A world proxy with the generator test height, enough for the old whole chunk call.
    private static World world() {
        return (World) Proxy.newProxyInstance(World.class.getClassLoader(), new Class<?>[] {World.class},
                (proxy, method, args) -> switch (method.getName()) {
                    case "getMinHeight" -> MIN_Y;
                    case "getMaxHeight" -> MAX_Y;
                    case "getName" -> "gen";
                    case "getSeed" -> 42L;
                    case "getKey" -> new NamespacedKey("test", "gen");
                    case "hashCode" -> 7;
                    case "equals" -> proxy == args[0];
                    case "toString" -> "world gen";
                    default -> throw new UnsupportedOperationException(method.getName());
                });
    }

    private static WorldGeneration generation(@Nullable World world, @Nullable ChunkGenerator generator,
            @Nullable BiomeProvider provider, List<BlockPopulator> populators) {
        return new WorldGeneration(INFO, world, generator, provider, populators, BLOCKS, BIOMES);
    }

    private static int index(int x, int y, int z) {
        return ((y - MIN_Y) * 16 + z) * 16 + x;
    }

    private static int[] terrain(WorldGeneration gen, int x, int z, int steps, int[] biomes) {
        int[] states = new int[HEIGHT * 256];
        gen.terrain(x, z, steps, states, MIN_Y, MAX_Y, BiomeColumn.of(MIN_Y, biomes));
        return states;
    }

    private static final int ALL_STEPS = WorldGeneration.STEP_NOISE | WorldGeneration.STEP_SURFACE
            | WorldGeneration.STEP_CAVES;

    /** A void world, every hook left as the API default. */
    static final class VoidGenerator extends ChunkGenerator {
    }

    /** A superflat world of four layers, built in the noise step. */
    static final class FlatGenerator extends ChunkGenerator {
        @Override
        public void generateNoise(WorldInfo info, Random random, int x, int z, ChunkData data) {
            int min = data.getMinHeight();
            data.setRegion(0, min, 0, 16, min + 1, 16, Material.BEDROCK);
            data.setRegion(0, min + 1, 0, 16, min + 3, 16, Material.DIRT);
            data.setRegion(0, min + 3, 0, 16, min + 4, 16, Material.GRASS_BLOCK);
            data.setBlock(16, min + 5, 0, Material.STONE);
        }

        @Override
        public boolean shouldGenerateDecorations(WorldInfo info, Random random, int x, int z) {
            return x % 2 == 0;
        }

        @Override
        public boolean shouldGenerateMobs(WorldInfo info, Random random, int x, int z) {
            return x == 4;
        }

        @Override
        public boolean shouldGenerateNoise() {
            return true;
        }
    }

    @Test
    void voidGeneratorKeepsTheChunkEmptyAndTurnsVanillaOff() {
        WorldGeneration gen = generation(world(), new VoidGenerator(), null, List.of());
        assertEquals(0, gen.plan(3, -7));
        int[] states = terrain(gen, 3, -7, ALL_STEPS, new int[BLOCKS_HIGH]);
        for (int s : states) {
            assertEquals(0, s);
        }
        assertEquals(GeneratorHost.FLAG_GENERATOR, gen.flags());
        assertEquals(Integer.MIN_VALUE, gen.baseHeight(0, 0, 0), "no base height keeps vanilla");
    }

    @Test
    void flatGeneratorWritesLayersAndKeepsChosenStages() {
        WorldGeneration gen = generation(null, new FlatGenerator(), null, List.of());
        assertEquals(WorldGeneration.PLAN_NOISE | WorldGeneration.PLAN_DECORATIONS, gen.plan(2, 5));
        assertEquals(WorldGeneration.PLAN_NOISE, gen.plan(1, 5));
        // Vanilla mobs of a new chunk only where the generator asks for them.
        assertEquals(
            WorldGeneration.PLAN_NOISE | WorldGeneration.PLAN_DECORATIONS | WorldGeneration.PLAN_MOBS,
            gen.plan(4, 5));
        int[] states = terrain(gen, 2, 5, WorldGeneration.STEP_NOISE, new int[BLOCKS_HIGH]);
        assertEquals(BLOCKS.state(Material.BEDROCK), states[index(4, MIN_Y, 9)]);
        assertEquals(BLOCKS.state(Material.DIRT), states[index(15, MIN_Y + 2, 15)]);
        assertEquals(BLOCKS.state(Material.GRASS_BLOCK), states[index(0, MIN_Y + 3, 0)]);
        assertEquals(0, states[index(0, MIN_Y + 4, 0)]);
        assertEquals(0, states[index(0, MIN_Y + 5, 0)], "writes outside the chunk are ignored");
        // The noise step alone runs only generateNoise.
        int[] none = terrain(gen, 2, 5, WorldGeneration.STEP_CAVES, new int[BLOCKS_HIGH]);
        assertEquals(0, none[index(4, MIN_Y, 9)]);
    }

    @Test
    void chunkDataReadsHeightsAndStopsAfterTheStep() {
        int[] states = new int[HEIGHT * 256];
        int[] biomes = new int[BLOCKS_HIGH];
        biomes[index(0, 70, 0)] = 2;
        GenChunkData data = new GenChunkData(states, MIN_Y, MAX_Y, BiomeColumn.of(MIN_Y, biomes), BLOCKS, BIOMES);
        data.setBlock(1, 70, 1, Material.STONE);
        data.setBlock(1, 90, 1, Material.WATER);
        assertEquals(Material.STONE, data.getType(1, 70, 1));
        assertEquals(Material.AIR, data.getType(1, MAX_Y, 1));
        assertEquals(90, data.getHeight(HeightMap.WORLD_SURFACE, 1, 1));
        assertEquals(70, data.getHeight(HeightMap.OCEAN_FLOOR, 1, 1));
        assertEquals(MIN_Y - 1, data.getHeight(HeightMap.WORLD_SURFACE, 2, 2));
        assertSame(OCEAN, data.getBiome(0, 70, 0));
        assertSame(PLAINS, data.getBiome(1, 70, 0), "one biome per block");
        assertSame(PLAINS, data.getBiome(0, 71, 0));
        assertSame(PLAINS, data.getBiome(15, 0, 15));
        assertThrows(IllegalArgumentException.class, () -> data.setBlock(0, 0, 0, Material.DIAMOND_SWORD));
        data.breakLink();
        assertThrows(IllegalStateException.class, () -> data.getType(1, 70, 1));
    }

    /** The old whole chunk call, used by void and flat plugins written before 1.17. */
    static final class OldGenerator extends ChunkGenerator {
        int calls;

        @Override
        public ChunkData generateChunkData(World world, Random random, int x, int z, BiomeGrid biome) {
            calls++;
            LegacyChunkData data = new LegacyChunkData(world.getMinHeight(), world.getMaxHeight(), BLOCKS);
            data.setBlock(0, 0, 0, Material.STONE);
            biome.setBiome(0, 0, 0, DESERT);
            biome.setBiome(3, 7, OCEAN);
            return data;
        }
    }

    @Test
    void oldWholeChunkCallReplacesOnlyWrittenSections() {
        OldGenerator old = new OldGenerator();
        WorldGeneration gen = generation(world(), old, null, List.of());
        int[] biomes = new int[BLOCKS_HIGH];
        int[] states = new int[HEIGHT * 256];
        states[index(5, -10, 5)] = BLOCKS.state(Material.DIRT);
        states[index(5, 10, 5)] = BLOCKS.state(Material.DIRT);
        assertTrue(gen.terrain(0, 0, ALL_STEPS, states, MIN_Y, MAX_Y, BiomeColumn.of(MIN_Y, biomes)),
                "the biome changed");
        assertEquals(BLOCKS.state(Material.STONE), states[index(0, 0, 0)]);
        assertEquals(0, states[index(5, 10, 5)], "a written section is replaced whole");
        assertEquals(BLOCKS.state(Material.DIRT), states[index(5, -10, 5)], "other sections stay");
        assertEquals(1, biomes[index(0, 0, 0)]);
        assertEquals(0, biomes[index(1, 0, 0)], "the block alone");
        // A column biome fills every block of the column.
        assertEquals(2, biomes[index(3, MIN_Y, 7)]);
        assertEquals(2, biomes[index(3, MAX_Y - 1, 7)]);
        assertEquals(0, biomes[index(3, MIN_Y, 6)]);
        assertEquals(1, old.calls);

        // A generator without the old call stops being asked after the first chunk.
        VoidGenerator modern = new VoidGenerator();
        WorldGeneration twice = generation(world(), modern, null, List.of());
        assertFalse(twice.terrain(0, 0, ALL_STEPS, new int[HEIGHT * 256], MIN_Y, MAX_Y,
                BiomeColumn.of(MIN_Y, new int[BLOCKS_HIGH])));
        assertFalse(twice.terrain(1, 0, ALL_STEPS, new int[HEIGHT * 256], MIN_Y, MAX_Y,
                BiomeColumn.of(MIN_Y, new int[BLOCKS_HIGH])));
    }

    /** Nine chunks of states and biomes standing in for the buffers Rust lends. */
    static final class Chunks implements GenLimitedRegion.ChunkIo {
        final List<int[]> states = new ArrayList<>();
        final List<int[]> biomes = new ArrayList<>();
        final List<Integer> loads = new ArrayList<>();

        Chunks() {
            for (int i = 0; i < 9; i++) {
                states.add(new int[HEIGHT * 256]);
                biomes.add(new int[BLOCKS_HIGH]);
            }
        }

        @Override
        public int[] states(int index) {
            loads.add(index);
            return states.get(index).clone();
        }

        @Override
        public int[] biomes(int index) {
            return biomes.get(index).clone();
        }

        @Override
        public void putStates(int index, int[] s) {
            states.set(index, s.clone());
        }

        @Override
        public void putBiomes(int index, int[] b) {
            biomes.set(index, b.clone());
        }
    }

    private static GenLimitedRegion region(Chunks chunks, RegionStore store) {
        return new GenLimitedRegion(world(), 10, -4, MIN_Y, MAX_Y, chunks, BLOCKS, BIOMES, store);
    }

    @Test
    void populatorWritesThroughTheLimitedRegion() {
        Chunks chunks = new Chunks();
        BlockPopulator pillar = new BlockPopulator() {
            @Override
            public void populate(WorldInfo info, Random random, int x, int z, LimitedRegion region) {
                int bx = region.getCenterBlockX();
                int bz = region.getCenterBlockZ();
                region.setType(bx + 3, 64, bz + 3, Material.GLOWSTONE);
                region.setType(bx - 1, 64, bz, Material.GLOWSTONE);
                assertTrue(region.isInRegion(bx - 16, MIN_Y, bz + 31));
                assertFalse(region.isInRegion(bx - 17, 64, bz));
                assertThrows(IllegalArgumentException.class, () -> region.getType(bx + 32, 64, bz));
                assertEquals(64, region.getHighestBlockYAt(bx + 3, bz + 3));
                assertSame(PLAINS, region.getBiome(bx, 64, bz));
            }
        };
        WorldGeneration gen = generation(world(), new VoidGenerator(), null, List.of(pillar));
        GenLimitedRegion region = region(chunks, RegionStore.memory());
        gen.populate(region);
        region.breakLink();
        assertEquals((1 << 4) | (1 << 3), region.written(), "the center and its west neighbour");
        assertEquals(BLOCKS.state(Material.GLOWSTONE), chunks.states.get(4)[index(3, 64, 3)]);
        assertEquals(BLOCKS.state(Material.GLOWSTONE), chunks.states.get(3)[index(15, 64, 0)]);
        assertEquals(List.of(4, 3), chunks.loads, "only touched chunks load");
        assertThrows(IllegalStateException.class, () -> region.getType(160, 64, -63));
    }

    @Test
    void populatorsSetBiomesOfSingleBlocks() {
        Chunks chunks = new Chunks();
        GenLimitedRegion region = region(chunks, RegionStore.memory());
        int bx = region.getCenterBlockX();
        int bz = region.getCenterBlockZ();
        region.setBiome(bx + 17, 70, bz + 5, DESERT);
        assertSame(DESERT, region.getBiome(bx + 17, 70, bz + 5));
        assertSame(DESERT, region.getComputedBiome(bx + 17, 70, bz + 5));
        assertSame(PLAINS, region.getBiome(bx + 18, 71, bz + 6), "the next block keeps its biome");
        assertSame(PLAINS, region.getBiome(bx + 17, 71, bz + 5));
        assertThrows(IllegalArgumentException.class, () -> region.setBiome(bx + 40, 70, bz, DESERT));
        region.breakLink();
        assertEquals(1 << 5, region.written(), "the east neighbour");
        assertEquals(1, chunks.biomes.get(5)[index(1, 70, 5)]);
        assertEquals(0, chunks.biomes.get(5)[index(2, 70, 5)]);
        assertEquals(0, chunks.biomes.get(4)[index(1, 70, 5)]);
    }

    @Test
    void biomeRunsCoverTheColumnInBlockOrder() {
        int[] ids = new int[BLOCKS_HIGH];
        ids[index(1, 70, 5)] = 1;
        ids[index(2, 70, 5)] = 1;
        Arrays.fill(ids, index(0, 300, 0), BLOCKS_HIGH, 2);
        Wire.Writer w = new Wire.Writer().i32(MIN_Y).i32(HEIGHT);
        BiomeRuns.write(w, ids);
        Wire.Reader in = new Wire.Reader(w.toBytes());
        BiomeRuns runs = BiomeRuns.read(in);
        assertArrayEquals(ids, runs.decode());
        assertEquals(1, runs.get(2, 70, 5));
        assertEquals(0, runs.get(3, 70, 5));
        assertEquals(0, runs.get(0, MIN_Y - 40, 0), "below the column reads its lowest block");
        assertEquals(2, runs.get(9, MAX_Y + 5, 9), "above the column reads its top block");
        assertTrue(runs.contains(2));
        assertFalse(runs.contains(3));
        Wire.Writer bad = new Wire.Writer().i32(MIN_Y).i32(HEIGHT).i32(1)
                .i32(256).i32(0);
        assertThrows(IllegalStateException.class,
                () -> BiomeRuns.read(new Wire.Reader(bad.toBytes())));
    }

    // A loot table by key, enough for the block state.
    private static LootTable loot(String key) {
        NamespacedKey k = NamespacedKey.minecraft(key);
        return (LootTable) Proxy.newProxyInstance(LootTable.class.getClassLoader(),
                new Class<?>[] {LootTable.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getKey", "key" -> k;
                    case "hashCode" -> key.hashCode();
                    case "equals" -> proxy == args[0];
                    default -> throw new UnsupportedOperationException(method.getName());
                });
    }

    @Test
    void blockStatesKeepBlockEntityDataWithTheirChunk() {
        Chunks chunks = new Chunks();
        RegionStore store = RegionStore.memory();
        GenLimitedRegion region = region(chunks, store);
        int bx = region.getCenterBlockX() + 2;
        int bz = region.getCenterBlockZ() + 2;
        region.setType(bx, 64, bz, Material.CHEST);
        BlockState state = region.getBlockState(bx, 64, bz);
        Chest chest = assertInstanceOf(Chest.class, state);
        chest.setLootTable(loot("chests/simple_dungeon"), 42L);
        assertNull(region.tileData(bx, 64, bz), "nothing changes before update");
        assertTrue(chest.update());
        assertEquals("minecraft:chests/simple_dungeon", region.tileData(bx, 64, bz).get("LootTable"));
        assertEquals(42L, region.tileData(bx, 64, bz).get("LootTableSeed"));
        BlockState again = region.getBlockState(bx, 64, bz);
        assertEquals(42L, ((Chest) again).getSeed());

        // Plugin data sits in the block entity and stays with an update and a copy.
        NamespacedKey key = new NamespacedKey("test", "mark");
        ((Chest) again).getPersistentDataContainer().set(key, PersistentDataType.INTEGER, 7);
        assertFalse(region.tileData(bx, 64, bz).containsKey("PublicBukkitValues"));
        Chest copy = (Chest) again.copy();
        assertEquals(7, copy.getPersistentDataContainer().get(key, PersistentDataType.INTEGER));
        assertTrue(again.update());
        assertEquals(Map.of("test:mark", 7), region.tileData(bx, 64, bz).get("PublicBukkitValues"));
        Chest marked = (Chest) region.getBlockState(bx, 64, bz);
        assertEquals(7, marked.getPersistentDataContainer().get(key, PersistentDataType.INTEGER));
        assertEquals(42L, marked.getSeed());

        region.setType(bx + 1, 70, bz, Material.SPAWNER);
        CreatureSpawner spawner = (CreatureSpawner) region.getBlockState(bx + 1, 70,
                bz);
        spawner.setSpawnedType(EntityType.ZOMBIE);
        region.setBlockState(bx + 1, 70, bz, spawner);
        assertEquals(EntityType.ZOMBIE,
                ((CreatureSpawner) region.getBlockState(bx + 1, 70, bz)).getSpawnedType());

        // Every block with a block entity is listed, set or not.
        region.setType(bx + 3, 60, bz, Material.CHEST);
        assertEquals(3, region.getTileEntities().size());
        // A block of another type drops the data.
        region.setType(bx + 1, 70, bz, Material.STONE);
        assertNull(region.tileData(bx + 1, 70, bz));
        region.breakLink();
        RegionStore.Extras kept = store.read(10, -4);
        assertEquals(1, kept.tiles.size(), "only the chest with a loot table was kept");
        assertEquals("minecraft:chest", kept.tiles.values().iterator().next().kind);
    }

    @Test
    void entitiesWaitForTheirChunkAndKeepWhatPluginsSet() {
        Chunks chunks = new Chunks();
        RegionStore store = RegionStore.memory();
        GenLimitedRegion region = region(chunks, store);
        Location at = new Location(world(), region.getCenterBlockX() - 4.5, 65,
                region.getCenterBlockZ() + 3.5);
        Zombie zombie = region.spawn(at, Zombie.class, z -> {
            z.setCustomName("Guard");
            z.setBaby(true);
            z.setAI(false);
            z.addScoreboardTag("guard");
        });
        assertEquals(EntityType.ZOMBIE, zombie.getType());
        assertEquals(at.getX(), zombie.getLocation().getX());
        assertTrue(zombie.isBaby());
        assertFalse(zombie.hasAI());
        assertEquals(1, region.getEntities().size());
        assertEquals(1, region.getEntitiesByClass(Zombie.class).size());
        Entity gone = region.spawnEntity(at, EntityType.PIG);
        gone.remove();
        assertEquals(1, region.getLivingEntities().size(), "removed entities are left out");
        region.breakLink();
        RegionStore.Extras west = store.read(9, -4);
        assertEquals(1, west.entities.size(), "saved in the chunk it stands in");
        Map<String, Object> data = west.entities.get(0).data;
        assertEquals("minecraft:zombie", data.get("id"));
        assertEquals("Guard", data.get("CustomName"));
        assertEquals((byte) 1, data.get("IsBaby"));
        assertEquals((byte) 1, data.get("NoAI"));
        assertEquals(List.of("guard"), data.get("Tags"));
        assertTrue(store.read(10, -4).entities.isEmpty());

        // A later populator of a neighbour sees the zombie and can move it.
        GenLimitedRegion next = new GenLimitedRegion(world(), 9, -4, MIN_Y, MAX_Y, new Chunks(), BLOCKS, BIOMES,
                store);
        Entity seen = next.getEntities().get(0);
        assertEquals("Guard", seen.getCustomName());
        seen.teleport(new Location(world(), 9 * 16 - 10, 70, -4 * 16 + 3));
        assertThrows(IllegalArgumentException.class,
                () -> seen.teleport(new Location(world(), 9 * 16 - 20, 70, -4 * 16 + 3)));
        next.breakLink();
        assertTrue(store.read(9, -4).entities.isEmpty());
        assertEquals(1, store.read(8, -4).entities.size());
    }

    @Test
    void treesNeedRustAndReportFailure() {
        GenLimitedRegion region = region(new Chunks(), RegionStore.memory());
        Location at = new Location(world(), region.getCenterBlockX(), 64,
                region.getCenterBlockZ());
        assertFalse(region.generateTree(at, new Random(1), TreeType.TREE));
        assertEquals("fancy_oak", GenLimitedRegion.treeFeature(TreeType.BIG_TREE));
        assertEquals("oak", GenLimitedRegion.treeFeature(TreeType.TREE));
        assertEquals("mega_spruce", GenLimitedRegion.treeFeature(TreeType.MEGA_REDWOOD));
    }

    @Test
    void questionAndLoadRandomsFollowPaper() {
        // Mth.getSeed then the world seed.
        int x = 7;
        int z = -3;
        long y = "should-structures".hashCode();
        long l = (long) (x * 3129871) ^ (long) z * 116129781L ^ y;
        l = l * l * 42317861L + l * 11L;
        assertEquals(new Random((l >> 16) ^ 42L).nextLong(),
                WorldGeneration.questionRandom(42L, x, "should-structures", z).nextLong());
        // The chunk load random of the old populator call.
        Random r = new Random(42L);
        long xr = r.nextLong() / 2L * 2L + 1L;
        long zr = r.nextLong() / 2L * 2L + 1L;
        assertEquals(new Random((long) x * xr + (long) z * zr ^ 42L).nextInt(),
                GeneratorHost.loadedRandom(42L, x, z).nextInt());
    }

    /** Structures only east of the origin. */
    static final class EastStructures extends ChunkGenerator {
        @Override
        public boolean shouldGenerateStructures(WorldInfo info, Random random, int x, int z) {
            return x >= 0;
        }
    }

    @Test
    void structuresAreAskedPerChunk() {
        WorldGeneration gen = generation(world(), new EastStructures(), null, List.of());
        assertTrue(gen.structures(3, 9));
        assertFalse(gen.structures(-1, 9));
        assertTrue(generation(world(), null, null, List.of()).structures(-1, 0));
        assertFalse(generation(world(), new VoidGenerator(), null, List.of()).structures(0, 0),
                "the API default keeps structures out");
    }

    @Test
    void populatorRandomFollowsTheDecorationSeed() {
        Random a = WorldGeneration.decorationRandom(42, 3, -5);
        Random b = new Random(42);
        long x = b.nextLong() | 1L;
        long z = b.nextLong() | 1L;
        Random c = new Random(3 * x + -5 * z ^ 42);
        assertEquals(c.nextLong(), a.nextLong());
        assertEquals(new Random(3 * 341873128712L + 4 * 132897987541L).nextInt(),
                WorldGeneration.random(3, 4).nextInt());
    }

    /** Desert below sea level, plains above, with the climate overload not used. */
    static final class LayerBiomes extends BiomeProvider {
        @Override
        public Biome getBiome(WorldInfo info, int x, int y, int z) {
            return y < 64 ? DESERT : PLAINS;
        }

        @Override
        public List<Biome> getBiomes(WorldInfo info) {
            return List.of(DESERT, PLAINS);
        }
    }

    /** Ocean where the continentalness is low. */
    static final class ClimateBiomes extends BiomeProvider {
        @Override
        public Biome getBiome(WorldInfo info, int x, int y, int z) {
            return PLAINS;
        }

        @Override
        public Biome getBiome(WorldInfo info, int x, int y, int z, BiomeParameterPoint point) {
            return point.getContinentalness() < 0 ? OCEAN : PLAINS;
        }

        @Override
        public List<Biome> getBiomes(WorldInfo info) {
            return List.of(OCEAN, PLAINS);
        }
    }

    @Test
    void biomeProvidersFillChunksAndListTheirBiomes() {
        WorldGeneration layers = generation(null, null, new LayerBiomes(), List.of());
        assertEquals(GeneratorHost.FLAG_PROVIDER, layers.flags());
        int[] out = new int[QUARTS];
        layers.chunkBiomes(2, 3, MIN_Y >> 2, HEIGHT / 4, out, 0, null);
        assertEquals(1, out[0], "y minus 64 is desert");
        assertEquals(0, out[(64 - MIN_Y) / 4 * 16 + 5], "y 64 is plains");
        assertArrayEquals(new int[] {1, 0}, layers.biomeList());
        assertEquals(0, layers.biomeAt(0, 20, 0, null));

        WorldGeneration climate = generation(null, null, new ClimateBiomes(), List.of());
        assertEquals(GeneratorHost.FLAG_PROVIDER | GeneratorHost.FLAG_CLIMATE, climate.flags());
        float[] values = new float[16 * 6];
        values[2] = -0.5f;
        int[] one = new int[16];
        climate.chunkBiomes(0, 0, 0, 1, one, 0, values);
        assertEquals(2, one[0], "low continentalness is ocean");
        assertEquals(0, one[1]);
        assertEquals(2, climate.biomeAt(0, 0, 0, new float[] {0, 0, -1, 0, 0, 0}));
        assertEquals(0, climate.biomeAt(0, 0, 0, null));
    }
}
