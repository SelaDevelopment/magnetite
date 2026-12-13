package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Predicate;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.QuartPos;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.ChunkMap;
import net.minecraft.server.level.ServerChunkCache;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.attribute.EnvironmentAttributeReader;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.biome.BiomeSource;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.chunk.status.WorldGenContext;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldGenSettings;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.PoolElementStructurePiece;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.TerrainAdjustment;
import net.minecraft.world.level.levelgen.structure.pieces.PiecesContainer;
import net.minecraft.world.level.levelgen.structure.pools.EmptyPoolElement;
import net.minecraft.world.level.levelgen.structure.pools.FeaturePoolElement;
import net.minecraft.world.level.levelgen.structure.pools.JigsawJunction;
import net.minecraft.world.level.levelgen.structure.pools.ListPoolElement;
import net.minecraft.world.level.levelgen.structure.pools.StructurePoolElement;
import net.minecraft.world.level.levelgen.structure.pools.StructureTemplatePool;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.levelgen.synth.NormalNoise;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.ServerLevelData;
import net.minecraft.world.level.storage.WorldData;

/** Dumps blocks placed by structure pieces and the noise stage with the Beardifier. */
public final class StructurePlaceDump {
    private StructurePlaceDump() {}

    private static NoiseBasedChunkGenerator generator;
    private static RandomState rs;
    private static NoiseGeneratorSettings settings;
    private static Aquifer.FluidPicker fluidPicker;
    private static BiomeSource biomeSource;
    private static PalettedContainerFactory containers;
    private static StructureTemplateManager templates;
    private static RegistryAccess access;
    private static BlockState solidBlock;
    private static int dimMinY;
    private static int dimHeight;
    private static long seed;
    private static BiomeManager biomeManager;
    private static ServerLevel serverLevel;
    private static final Map<Long, ProtoChunk> BIOME_CHUNKS = new HashMap<>();

    /** Entry point. */
    @SuppressWarnings("unchecked")
    public static void run(String[] args) throws Exception {
        String dim = args[0];
        seed = Long.parseLong(args[1]);
        int radius = Integer.parseInt(args[2]);
        String filterArg = args.length > 3 ? args[3] : "all";
        int limit = args.length > 4 ? Integer.parseInt(args[4]) : 12;
        Set<String> filter = new HashSet<>();
        if (!filterArg.equals("all")) {
            for (String s : filterArg.split(",")) {
                filter.add(s.startsWith("minecraft:") ? s : "minecraft:" + s);
            }
        }
        dimMinY = dim.equals("overworld") ? -64 : 0;
        dimHeight = dim.equals("overworld") ? 384 : 256;

        try (VanillaContext ctx = VanillaContext.load()) {
            ResourceKey<Level> levelKey = dim.equals("overworld") ? Level.OVERWORLD : dim.equals("nether") ? Level.NETHER : Level.END;
            access = ctx.registries().compositeAccess();
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            Holder<NoiseGeneratorSettings> settingsHolder = access.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(dim)));
            settings = settingsHolder.value();
            if (dim.equals("end")) {
                biomeSource = TheEndBiomeSource.create(access.lookupOrThrow(Registries.BIOME));
            } else {
                Holder<MultiNoiseBiomeSourceParameterList> preset = access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                    .getOrThrow(dim.equals("nether") ? MultiNoiseBiomeSourceParameterLists.NETHER : MultiNoiseBiomeSourceParameterLists.OVERWORLD);
                biomeSource = MultiNoiseBiomeSource.createFromPreset(preset);
            }
            generator = new NoiseBasedChunkGenerator(biomeSource, settingsHolder);
            Field fluidField = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker");
            fluidField.setAccessible(true);
            fluidPicker = ((Supplier<Aquifer.FluidPicker>) fluidField.get(generator)).get();
            rs = RandomState.createForGenerator(noises, seed, generator, LevelHeightAccessor.create(dimMinY, dimHeight));
            containers = PalettedContainerFactory.create(access);
            solidBlock = DumpUtil.solidBlock(settings);
            biomeManager = new BiomeManager(stored(), BiomeManager.obfuscateSeed(seed));
            Holder<DimensionType> dimHolder = access.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(
                dim.equals("overworld") ? BuiltinDimensionTypes.OVERWORLD
                    : dim.equals("nether") ? BuiltinDimensionTypes.NETHER
                    : BuiltinDimensionTypes.END);
            serverLevel = DumpUtil.alloc(ServerLevel.class);
            DumpUtil.set(serverLevel, "registryAccess", access);
            DumpUtil.set(serverLevel, "dimensionTypeRegistration", dimHolder);
            MinecraftServer server = DumpUtil.alloc(DedicatedServer.class);
            WorldGenSettings wgs = DumpUtil.alloc(WorldGenSettings.class);
            DumpUtil.set(wgs, "options", new WorldOptions(seed, false, false));
            DumpUtil.set(server, "worldGenSettings", wgs);
            DumpUtil.set(server, "worldData", Proxy.newProxyInstance(StructurePlaceDump.class.getClassLoader(),
                new Class<?>[] {WorldData.class}, (px, m, ar) -> {
                    if (m.getName().equals("isFlatWorld")) {
                        return false;
                    }
                    if (m.getName().equals("enabledFeatures")) {
                        return FeatureFlags.VANILLA_SET;
                    }
                    throw new UnsupportedOperationException("worldData." + m.getName());
                }));
            DumpUtil.set(serverLevel, "server", server);
            ServerChunkCache cache = DumpUtil.alloc(ServerChunkCache.class);
            ChunkMap map = DumpUtil.alloc(ChunkMap.class);
            DumpUtil.set(map, "entityMap", new Int2ObjectOpenHashMap<>());
            DumpUtil.set(map, "worldGenContext", new WorldGenContext(serverLevel, generator, null, null, null, null));
            DumpUtil.set(cache, "chunkMap", map);
            DumpUtil.set(serverLevel, "chunkSource", cache);
            Object ld = levelData();
            DumpUtil.set(serverLevel, "levelData", ld);
            DumpUtil.set(serverLevel, "serverLevelData", ld);

            Field rm = VanillaContext.class.getDeclaredField("resources");
            rm.setAccessible(true);
            ResourceManager resources = (ResourceManager) rm.get(ctx);
            Path tmp = Files.createTempDirectory("structplacedump");
            LevelStorageSource.LevelStorageAccess storage = LevelStorageSource.createDefault(tmp).createAccess("w");
            templates = new StructureTemplateManager(resources, storage, DataFixers.getDataFixer(), BuiltInRegistries.BLOCK);

            // Generate the starts of the region plus a margin like the reference range of vanilla.
            int margin = 9;
            ChunkGeneratorStructureStateHolder st = new ChunkGeneratorStructureStateHolder(levelKey, noises, radius + margin);
            Map<Long, List<Started>> startsByChunk = st.starts;
            allStarts = startsByChunk;

            Registry<Structure> registry = access.lookupOrThrow(Registries.STRUCTURE);
            Map<Integer, List<Structure>> byStep = new TreeMap<>();
            registry.stream().forEach(s -> byStep.computeIfAbsent(s.step().ordinal(), k -> new ArrayList<>()).add(s));

            StringBuilder out = new StringBuilder();
            StringBuilder order = new StringBuilder();
            for (var e : byStep.entrySet()) {
                int i = 0;
                for (Structure s : e.getValue()) {
                    order.append("order ").append(e.getKey()).append(' ').append(i++).append(' ').append(registry.getKey(s)).append('\n');
                }
            }
            out.append(order);

            // Collect chunk candidates per structure.
            Map<String, List<int[]>> perStructure = new TreeMap<>();
            for (int cx = -radius; cx < radius; cx++) {
                for (int cz = -radius; cz < radius; cz++) {
                    BoundingBox cb = new BoundingBox(cx * 16, dimMinY, cz * 16, cx * 16 + 15, dimMinY + dimHeight - 1, cz * 16 + 15);
                    Set<String> seen = new HashSet<>();
                    for (Started s : referencing(startsByChunk, cx, cz, cb)) {
                        boolean pieceHit = false;
                        for (StructurePiece p : s.start.getPieces()) {
                            if (p.getBoundingBox().intersects(cb)) {
                                pieceHit = true;
                                break;
                            }
                        }
                        if (pieceHit && (filter.isEmpty() || filter.contains(s.id)) && seen.add(s.id)) {
                            perStructure.computeIfAbsent(s.id, k -> new ArrayList<>()).add(new int[] {cx, cz});
                        }
                    }
                }
            }
            // The chunk set is the first few chunks of each structure, spread over the list.
            Map<Long, Set<String>> chosen = new TreeMap<>();
            for (var e : perStructure.entrySet()) {
                List<int[]> l = e.getValue();
                int n = Math.min(limit, l.size());
                for (int k = 0; k < n; k++) {
                    int[] c = l.get((int) ((long) k * l.size() / n));
                    chosen.computeIfAbsent(((long) c[0] << 32) ^ (c[1] & 0xffffffffL), z -> new HashSet<>()).add(e.getKey());
                }
            }

            Set<Long> beardChunks = new HashSet<>();
            int chunksDone = 0;
            for (var ce : chosen.entrySet()) {
                int cx = (int) (ce.getKey() >> 32);
                int cz = ce.getKey().intValue();
                BoundingBox cb = new BoundingBox(cx * 16, dimMinY, cz * 16, cx * 16 + 15, dimMinY + dimHeight - 1, cz * 16 + 15);
                List<Started> refs = referencing(startsByChunk, cx, cz, cb);
                Beardifier beard = beardifierFor(new ChunkPos(cx, cz), refs);
                ProtoChunk plain = fillNoise(cx, cz, Beardifier.EMPTY);
                ProtoChunk withBeard = fillNoise(cx, cz, beard);
                short[] base = ids(plain);
                short[] terrain = ids(withBeard);
                boolean adapted = false;
                for (Started s : refs) {
                    if (s.start.getStructure().terrainAdaptation() != TerrainAdjustment.NONE) {
                        adapted = true;
                    }
                }
                if (adapted) {
                    out.append("beard ").append(cx).append(' ').append(cz).append('\n');
                    diff(out, base, terrain);
                }
                // Place each structure type on a fresh copy of the adapted terrain.
                for (String id : ce.getValue()) {
                    ProtoChunk work = fillNoise(cx, cz, beard);
                    Region region = new Region(work, cx, cz);
                    WorldGenLevel level = (WorldGenLevel) Proxy.newProxyInstance(
                        StructurePlaceDump.class.getClassLoader(), new Class<?>[] {WorldGenLevel.class}, region);
                    StructureManager manager = new StructureManager(level, new WorldOptions(seed, false, false), null);
                    DumpUtil.set(serverLevel, "structureManager", manager);
                    WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long deco = random.setDecorationSeed(seed, cx * 16, cz * 16);
                    Structure target = registry.getValue(Identifier.parse(id));
                    int index = byStep.get(target.step().ordinal()).indexOf(target);
                    random.setFeatureSeed(deco, index, target.step().ordinal());
                    BoundingBox chunkBB = new BoundingBox(cx * 16, dimMinY + 1, cz * 16, cx * 16 + 15, dimMinY + dimHeight - 1, cz * 16 + 15);
                    String error = "";
                    try {
                        for (Started s : refs) {
                            if (s.id.equals(id)) {
                                placeStart(s.start, level, manager, random, chunkBB, new ChunkPos(cx, cz));
                            }
                        }
                    } catch (Throwable t) {
                        StringBuilder sb = new StringBuilder(t.toString().replace('\n', ' '));
                        StackTraceElement[] frames = t.getStackTrace();
                        for (int k = 0; k < Math.min(8, frames.length); k++) {
                            String cn = frames[k].getClassName();
                            sb.append(" @ ").append(cn.substring(cn.lastIndexOf('.') + 1)).append('.').append(frames[k].getMethodName());
                        }
                        error = sb.toString();
                    }
                    out.append("place ").append(id).append(' ').append(cx).append(' ').append(cz).append(' ').append(error.isEmpty() ? "ok" : "error " + error).append('\n');
                    out.append("tsum ").append(Arrays.hashCode(terrain)).append((char) 10);
                    diff(out, terrain, ids(work));
                    if (System.getenv("MAG_NTSUM") != null) {
                        for (int dz = -1; dz <= 1; dz++) {
                            for (int dx = -1; dx <= 1; dx++) {
                                if (dx != 0 || dz != 0) {
                                    out.append("ntsum ").append(dx).append(' ').append(dz).append(' ')
                                        .append(Arrays.hashCode(ids(neighbor(cx + dx, cz + dz)))).append((char) 10);
                                }
                            }
                        }
                    }
                    region.dumpNeighbors(out);
                    region.dumpEntities(out);
                }
                chunksDone++;
            }
            String suffix = dim + "_" + seed + "_" + radius + (filter.isEmpty() ? "" : "_" + String.join("-", filter).replace("minecraft:", ""));
            Path file = Path.of("oracle", "worldgen", "structplace_" + suffix + ".txt");
            Files.createDirectories(file.getParent());
            Files.writeString(file, out.toString());
            DumpUtil.log("structplace " + suffix + " chunks=" + chunksDone);
        }
    }

    private static Map<Long, List<Started>> allStarts;
    private static final Map<Long, ProtoChunk> NEIGHBORS = new HashMap<>();

    // Noise stage chunk with its Beardifier, used for heights outside the chunk being placed.
    private static ProtoChunk neighbor(int cx, int cz) {
        long key = ((long) cx << 32) ^ (cz & 0xffffffffL);
        return NEIGHBORS.computeIfAbsent(key, k -> {
            try {
                BoundingBox cb = new BoundingBox(cx * 16, dimMinY, cz * 16, cx * 16 + 15, dimMinY + dimHeight - 1, cz * 16 + 15);
                return fillNoise(cx, cz, beardifierFor(new ChunkPos(cx, cz), referencing(allStarts, cx, cz, cb)));
            } catch (Exception e) {
                throw new IllegalStateException(e);
            }
        });
    }

    private static Object levelData() {
        return Proxy.newProxyInstance(StructurePlaceDump.class.getClassLoader(),
            new Class<?>[] {ServerLevelData.class}, (px, mm, ar) -> {
                if (mm.getName().equals("getDifficulty")) {
                    return Difficulty.NORMAL;
                }
                if (mm.getName().equals("isHardcore")) {
                    return false;
                }
                throw new UnsupportedOperationException("levelData." + mm.getName());
            });
    }

    // Same as StructureStart.placeInChunk but feature elements are skipped, the Rust side has no features here.
    private static void placeStart(StructureStart start, WorldGenLevel level, StructureManager manager, WorldgenRandom random, BoundingBox chunkBB, ChunkPos chunkPos) {
        List<StructurePiece> pieces = start.getPieces();
        if (pieces.isEmpty()) {
            return;
        }
        BoundingBox centerBB = pieces.get(0).getBoundingBox();
        BlockPos center = centerBB.getCenter();
        BlockPos reference = new BlockPos(center.getX(), centerBB.minY(), center.getZ());
        for (StructurePiece p : pieces) {
            if (!p.getBoundingBox().intersects(chunkBB)) {
                continue;
            }
            if (p instanceof PoolElementStructurePiece pe) {
                if (hasFeature(pe.getElement())) {
                    continue;
                }
                stripFeatures(pe.getElement());
            }
            p.postProcess(level, manager, generator, random, chunkBB, chunkPos, reference);
        }
        start.getStructure().afterPlace(level, manager, generator, random, chunkBB, chunkPos, new PiecesContainer(pieces));
    }

    private static boolean hasFeature(StructurePoolElement e) {
        return e instanceof FeaturePoolElement;
    }

    // Replaces feature members of list elements by empty elements so the other members still place.
    @SuppressWarnings("unchecked")
    private static void stripFeatures(StructurePoolElement e) {
        if (e instanceof ListPoolElement l) {
            try {
                Field f = ListPoolElement.class.getDeclaredField("elements");
                f.setAccessible(true);
                List<StructurePoolElement> list = new ArrayList<>((List<StructurePoolElement>) f.get(l));
                for (int i = 0; i < list.size(); i++) {
                    if (hasFeature(list.get(i))) {
                        list.set(i, EmptyPoolElement.INSTANCE);
                    } else {
                        stripFeatures(list.get(i));
                    }
                }
                f.set(l, list);
            } catch (ReflectiveOperationException ex) {
                throw new IllegalStateException(ex);
            }
        }
    }

    private record Started(String id, StructureStart start) {}

    // Starts of a region, generated like the structure dump.
    private static final class ChunkGeneratorStructureStateHolder {
        final Map<Long, List<Started>> starts = new HashMap<>();

        ChunkGeneratorStructureStateHolder(ResourceKey<Level> levelKey, HolderLookup.RegistryLookup<NormalNoise> noises, int radius) throws Exception {
            var state = ChunkGeneratorStructureState.createForNormal(
                rs, seed, new ChunkPos(0, 0), biomeSource, access.lookupOrThrow(Registries.STRUCTURE_SET));
            Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
            LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
            for (int cx = -radius; cx < radius; cx++) {
                for (int cz = -radius; cz < radius; cz++) {
                    for (Holder<StructureSet> set : state.possibleStructureSets()) {
                        var placement = set.value().placement();
                        List<StructureSet.StructureSelectionEntry> structures = set.value().structures();
                        if (!placement.isStructureChunk(state, cx, cz)) {
                            continue;
                        }
                        List<StructureSet.StructureSelectionEntry> options = new ArrayList<>(structures);
                        int total = 0;
                        for (var o : options) {
                            total += o.weight();
                        }
                        WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(0L));
                        random.setLargeFeatureSeed(seed, cx, cz);
                        if (structures.size() == 1) {
                            add(structures.get(0), levelKey, climate, cx, cz, accessor);
                            continue;
                        }
                        while (!options.isEmpty()) {
                            int choice = random.nextInt(total);
                            int index = 0;
                            for (var o : options) {
                                choice -= o.weight();
                                if (choice < 0) {
                                    break;
                                }
                                index++;
                            }
                            var selected = options.get(index);
                            if (add(selected, levelKey, climate, cx, cz, accessor)) {
                                break;
                            }
                            options.remove(index);
                            total -= selected.weight();
                        }
                    }
                }
            }
        }

        private boolean add(StructureSet.StructureSelectionEntry entry, ResourceKey<Level> level, Climate.Sampler climate, int cx, int cz, LevelHeightAccessor accessor) {
            Structure structure = entry.structure().value();
            Predicate<Holder<Biome>> valid = structure.biomes()::contains;
            StructureStart start = structure.generate(
                entry.structure(), level, access, generator, biomeSource, climate, rs, templates, seed, new ChunkPos(cx, cz), accessor, valid);
            if (start == null) {
                return false;
            }
            String id = entry.structure().unwrapKey().get().identifier().toString();
            starts.computeIfAbsent(((long) cx << 32) ^ (cz & 0xffffffffL), k -> new ArrayList<>()).add(new Started(id, start));
            return true;
        }
    }

    // Starts whose box reaches a chunk, in chunk order.
    private static List<Started> referencing(Map<Long, List<Started>> byChunk, int cx, int cz, BoundingBox cb) {
        List<Started> out = new ArrayList<>();
        for (int dx = -8; dx <= 8; dx++) {
            for (int dz = -8; dz <= 8; dz++) {
                List<Started> l = byChunk.get(((long) (cx + dx) << 32) ^ ((cz + dz) & 0xffffffffL));
                if (l == null) {
                    continue;
                }
                for (Started s : l) {
                    if (s.start.getBoundingBox().intersects(cb.minX(), cb.minZ(), cb.maxX(), cb.maxZ())) {
                        out.add(s);
                    }
                }
            }
        }
        return out;
    }

    // Same logic as Beardifier.forStructuresInChunk over an explicit start list.
    private static Beardifier beardifierFor(ChunkPos chunkPos, List<Started> refs) {
        List<Beardifier.Rigid> rigids = new ArrayList<>();
        List<JigsawJunction> junctions = new ArrayList<>();
        BoundingBox any = null;
        int chunkStartBlockX = chunkPos.getMinBlockX();
        int chunkStartBlockZ = chunkPos.getMinBlockZ();
        for (Started s : refs) {
            StructureStart start = s.start;
            TerrainAdjustment adj = start.getStructure().terrainAdaptation();
            if (adj == TerrainAdjustment.NONE) {
                continue;
            }
            for (StructurePiece piece : start.getPieces()) {
                if (!piece.isCloseToChunk(chunkPos, 12)) {
                    continue;
                }
                if (piece instanceof PoolElementStructurePiece poolPiece) {
                    if (poolPiece.getElement().getProjection() == StructureTemplatePool.Projection.RIGID) {
                        rigids.add(new Beardifier.Rigid(poolPiece.getBoundingBox(), adj, poolPiece.getGroundLevelDelta()));
                        any = any == null ? piece.getBoundingBox() : BoundingBox.encapsulating(any, piece.getBoundingBox());
                    }
                    for (JigsawJunction j : poolPiece.getJunctions()) {
                        int jx = j.getSourceX();
                        int jz = j.getSourceZ();
                        if (jx > chunkStartBlockX - 12 && jz > chunkStartBlockZ - 12 && jx < chunkStartBlockX + 15 + 12 && jz < chunkStartBlockZ + 15 + 12) {
                            junctions.add(j);
                            BoundingBox jb = new BoundingBox(new BlockPos(jx, j.getSourceGroundY(), jz));
                            any = any == null ? jb : BoundingBox.encapsulating(any, jb);
                        }
                    }
                } else {
                    rigids.add(new Beardifier.Rigid(piece.getBoundingBox(), adj, 0));
                    any = any == null ? piece.getBoundingBox() : BoundingBox.encapsulating(any, piece.getBoundingBox());
                }
            }
        }
        if (any == null) {
            return Beardifier.EMPTY;
        }
        return new Beardifier(List.copyOf(rigids), List.copyOf(junctions), any.inflatedBy(24));
    }

    private static ProtoChunk fillNoise(int cx, int cz, Beardifier beard) throws Exception {
        LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
        ProtoChunk chunk = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, accessor, containers, null);
        NoiseSettings ns = settings.noiseSettings().clampToHeightAccessor(accessor);
        DensityVolume volume = new DensityVolume(16, ns.height(), 16, cx * 16, ns.minY(), cz * 16);
        for (int dx = -1; dx <= 1; dx++) {
            for (int dz = -1; dz <= 1; dz++) {
                biomeChunk(cx + dx, cz + dz);
            }
        }
        chunk.setPersistedStatus(ChunkStatus.BIOMES);
        try (NoiseChunk nc = DumpUtil.noiseChunk(settings, rs, fluidPicker, volume, beard)) {
            DumpUtil.fillNoise(chunk, nc, solidBlock);
        }
        // Vanilla snapshots the worldgen heightmaps when terrain ends, before any structure places blocks.
        Heightmap.primeHeightmaps(chunk, EnumSet.of(Heightmap.Types.WORLD_SURFACE_WG, Heightmap.Types.OCEAN_FLOOR_WG));
        chunk.setPersistedStatus(ChunkStatus.TERRAIN);
        return chunk;
    }

    private static ProtoChunk biomeChunk(int cx, int cz) {
        long key = ((long) cx << 32) ^ (cz & 0xffffffffL);
        return BIOME_CHUNKS.computeIfAbsent(key, k -> {
            int quartsY = QuartPos.fromBlock(dimHeight);
            int baseQy = QuartPos.fromBlock(dimMinY);
            Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
            NoiseBiomeResolver r = biomeSource.createResolverForChunk(climate, cx * 4, baseQy, cz * 4, 4, quartsY, 4);
            ProtoChunk pc = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, LevelHeightAccessor.create(dimMinY, dimHeight), containers, null);
            pc.fillNoiseBiomesFromNoise(containers, r);
            pc.setPersistedStatus(ChunkStatus.NOISE_BIOMES);
            return pc;
        });
    }

    private static NoiseBiomeResolver stored() {
        return (qx, qy, qz) -> biomeChunk(qx >> 2, qz >> 2).getNoiseBiomeChunk().getNoiseBiome(qx, qy, qz);
    }

    private static short[] ids(ProtoChunk chunk) {
        short[] out = new short[dimHeight * 256];
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        int bx = chunk.getPos().getMinBlockX();
        int bz = chunk.getPos().getMinBlockZ();
        for (int y = 0; y < dimHeight; y++) {
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    out[(y * 16 + z) * 16 + x] = (short) Block.BLOCK_STATE_REGISTRY.getId(chunk.getBlockState(p.set(bx + x, dimMinY + y, bz + z)));
                }
            }
        }
        return out;
    }

    // Writes one line of index and block id tokens for every changed block.
    private static void diff(StringBuilder out, short[] a, short[] b) {
        int n = 0;
        StringBuilder body = new StringBuilder();
        for (int i = 0; i < a.length; i++) {
            if (a[i] != b[i]) {
                n++;
                body.append(i).append(':').append(b[i] & 0xffff).append(' ');
            }
        }
        out.append("diff ").append(n).append('\n').append(body).append('\n');
    }

    // Minimal world gen level over a three by three region of prototype chunks.
    private static final class Region implements InvocationHandler {
        final ProtoChunk chunk;
        final int cx;
        final int cz;
        final Map<Long, ProtoChunk> region = new LinkedHashMap<>();
        final Map<BlockPos, BlockEntity> blockEntities = new LinkedHashMap<>();
        final List<String> entities = new ArrayList<>();

        Region(ProtoChunk chunk, int cx, int cz) {
            this.chunk = chunk;
            this.cx = cx;
            this.cz = cz;
            region.put(((long) cx << 32) ^ (cz & 0xffffffffL), chunk);
        }

        boolean inY(BlockPos p) {
            return p.getY() >= dimMinY && p.getY() < dimMinY + dimHeight;
        }

        boolean inRegion(BlockPos p) {
            return Math.abs((p.getX() >> 4) - cx) <= 1 && Math.abs((p.getZ() >> 4) - cz) <= 1;
        }

        boolean inside(BlockPos p) {
            return inY(p) && inRegion(p);
        }

        ProtoChunk regionChunk(int x, int z) {
            return region.computeIfAbsent(((long) x << 32) ^ (z & 0xffffffffL), k -> {
                try {
                    BoundingBox cb = new BoundingBox(x * 16, dimMinY, z * 16, x * 16 + 15, dimMinY + dimHeight - 1, z * 16 + 15);
                    return fillNoise(x, z, beardifierFor(new ChunkPos(x, z), referencing(allStarts, x, z, cb)));
                } catch (Exception e) {
                    throw new IllegalStateException(e);
                }
            });
        }

        BlockState get(BlockPos p) {
            if (!inY(p)) {
                return Blocks.AIR.defaultBlockState();
            }
            if (inRegion(p)) {
                return regionChunk(p.getX() >> 4, p.getZ() >> 4).getBlockState(p);
            }
            return neighbor(p.getX() >> 4, p.getZ() >> 4).getBlockState(p);
        }

        void dumpNeighbors(StringBuilder out) throws Exception {
            for (var e : region.entrySet()) {
                int x = (int) (e.getKey() >> 32);
                int z = e.getKey().intValue();
                if (x == cx && z == cz) {
                    continue;
                }
                short[] before = ids(neighbor(x, z));
                short[] after = ids(e.getValue());
                if (!Arrays.equals(before, after)) {
                    out.append("nbr ").append(x - cx).append(' ').append(z - cz).append((char) 10);
                    diff(out, before, after);
                }
            }
        }

        void dumpEntities(StringBuilder out) {
            for (var e : blockEntities.entrySet()) {
                BlockPos p = e.getKey();
                CompoundTag tag = e.getValue().saveWithFullMetadata(access);
                String loot = tag.getString("LootTable").orElse("-");
                String lootSeed = tag.getLong("LootTableSeed").map(String::valueOf).orElse("-");
                String entity = "-";
                var spawn = tag.getCompound("SpawnData");
                if (spawn.isPresent()) {
                    entity = spawn.get().getCompound("entity").flatMap(c -> c.getString("id")).orElse("-");
                }
                String id = tag.getString("id").orElse("-");
                out.append("be ").append(p.getX()).append(' ').append(p.getY()).append(' ').append(p.getZ()).append(' ')
                    .append(id).append(' ').append(loot).append(' ').append(lootSeed).append(' ').append(entity).append('\n');
            }
            for (String s : entities) {
                out.append("ent ").append(s).append('\n');
            }
        }

        @Override
        @SuppressWarnings("unchecked")
        public Object invoke(Object proxy, Method m, Object[] a) throws Throwable {
            String n = m.getName();
            int c = a == null ? 0 : a.length;
            switch (n) {
                case "hashCode":
                    return System.identityHashCode(proxy);
                case "equals":
                    return proxy == a[0];
                case "toString":
                    return "StructurePlaceRegion";
                case "getBlockState":
                    return get((BlockPos) a[0]);
                case "getFluidState":
                    return get((BlockPos) a[0]).getFluidState();
                case "getMinY":
                    return dimMinY;
                case "getHeight":
                    if (c == 0) {
                        return dimHeight;
                    }
                    if (c == 3) {
                        int x = (Integer) a[1];
                        int z = (Integer) a[2];
                        Heightmap.Types t = (Heightmap.Types) a[0];
                        ProtoChunk src = chunk;
                        if ((x >> 4) != cx || (z >> 4) != cz) {
                            src = neighbor(x >> 4, z >> 4);
                        }
                        if (!src.hasPrimedHeightmap(t)) {
                            Heightmap.primeHeightmaps(src, EnumSet.of(t));
                        }
                        return src.getHeight(t, x & 15, z & 15) + 1;
                    }
                    break;
                case "setBlock":
                    if (c == 4) {
                        BlockPos pos = (BlockPos) a[0];
                        BlockState state = (BlockState) a[1];
                        if (!inside(pos)) {
                            return false;
                        }
                        BlockState old = regionChunk(pos.getX() >> 4, pos.getZ() >> 4).setBlockState(pos, state, (Integer) a[2]);
                        if (!state.hasBlockEntity() && old != null && old.hasBlockEntity()) {
                            blockEntities.remove(pos);
                        }
                        return true;
                    }
                    break;
                case "getBlockEntity": {
                    BlockPos pos = ((BlockPos) a[0]).immutable();
                    BlockEntity be = blockEntities.get(pos);
                    if (be == null && inside(pos)) {
                        BlockState state = get(pos);
                        if (state.getBlock() instanceof EntityBlock eb) {
                            be = eb.newBlockEntity(pos, state);
                            if (be != null) {
                                blockEntities.put(pos, be);
                            }
                        }
                    }
                    if (a.length == 2) {
                        return be != null && be.getType() == a[1] ? Optional.of(be) : Optional.empty();
                    }
                    return be;
                }
                case "isStateAtPosition":
                    return ((Predicate<BlockState>) a[1]).test(get((BlockPos) a[0]));
                case "removeBlock":
                case "destroyBlock":
                    return false;
                case "getSeed":
                    return seed;
                case "getCurrentDifficultyAt":
                    return new DifficultyInstance(Difficulty.NORMAL, 0L, 0L, 0.0F);
                case "isClientSide":
                    return false;
                case "getLevelData":
                    return levelData();
                case "environmentAttributes":
                    return EnvironmentAttributeReader.EMPTY;
                case "getLevel":
                    return serverLevel;
                case "getRandom":
                    return new XoroshiroRandomSource(1L);
                case "enabledFeatures":
                    return FeatureFlags.VANILLA_SET;
                case "getSeaLevel":
                    return settings.seaLevel();
                case "getBiome":
                    if (c == 3) {
                        // Chunks store upscaled block biomes and clamp the height like vanilla.
                        int y = Math.clamp((Integer) a[1], dimMinY, dimMinY + dimHeight - 1);
                        return biomeManager.getBiome((Integer) a[0], y, (Integer) a[2]);
                    }
                    break;
                case "registryAccess":
                    return access;
                case "getChunk":
                    if (c >= 1) {
                        return chunk;
                    }
                    break;
                case "scheduleTick":
                case "setCurrentlyGenerating":
                case "levelEvent":
                case "gameEvent":
                case "playSound":
                case "addParticle":
                    return null;
                case "addFreshEntity":
                case "addFreshEntityWithPassengers": {
                    Entity e = (Entity) a[0];
                    BlockPos p = e.blockPosition();
                    entities.add(BuiltInRegistries.ENTITY_TYPE.getKey(e.getType()) + " " + p.getX() + " " + p.getY() + " " + p.getZ());
                    return true;
                }
                default:
                    break;
            }
            if (m.isDefault()) {
                return InvocationHandler.invokeDefault(proxy, m, a);
            }
            throw new UnsupportedOperationException("level." + n + "/" + c);
        }
    }
}
