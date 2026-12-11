package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import java.io.ByteArrayOutputStream;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.QuartPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.util.StaticCache2D;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.biome.BiomeResolver;
import net.minecraft.world.level.biome.BiomeSource;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkPyramid;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.chunk.status.ChunkStep;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.material.rule.MaterialRule;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

/** Runs vanilla biome decoration on a region of terrain chunks and dumps the changed blocks. */
public final class FeatureDump {
    private FeatureDump() {}

    private static NoiseBasedChunkGenerator generator;
    private static RandomState rs;
    private static NoiseGeneratorSettings settings;
    private static Aquifer.FluidPicker fluidPicker;
    private static BiomeSource biomeSource;
    private static PalettedContainerFactory containers;
    private static RegistryAccess access;
    private static DimensionType dimensionType;
    private static Holder<DimensionType> dimensionHolder;
    private static ServerLevel serverLevel;
    private static int dimMinY;
    private static int dimHeight;
    private static long seed;
    private static String forceName;
    private static Method doFill;
    private static Method buildSurface;
    private static Method generateCarvers;

    /** Entry point. */
    @SuppressWarnings("unchecked")
    public static void run(String[] args) throws Exception {
        String dim = args[0];
        seed = Long.parseLong(args[1]);
        switch (dim) {
            case "overworld" -> {
                dimMinY = -64;
                dimHeight = 384;
            }
            case "nether", "end" -> {
                dimMinY = 0;
                dimHeight = 256;
            }
            default -> throw new IllegalArgumentException(dim);
        }
        try (VanillaContext ctx = VanillaContext.load()) {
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
            rs = RandomState.create(noises, seed, settings);
            containers = PalettedContainerFactory.create(access);
            ResourceKey<DimensionType> dtKey = dim.equals("overworld")
                ? BuiltinDimensionTypes.OVERWORLD
                : dim.equals("nether") ? BuiltinDimensionTypes.NETHER : BuiltinDimensionTypes.END;
            dimensionHolder = access.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(dtKey);
            dimensionType = dimensionHolder.value();

            doFill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", NoiseChunk.class, ChunkAccess.class);
            buildSurface = NoiseBasedChunkGenerator.class.getDeclaredMethod(
                "buildSurface", ChunkAccess.class, NoiseChunk.class, RandomState.class, BiomeManager.class, Set.class, MaterialRule.class);
            generateCarvers = NoiseBasedChunkGenerator.class.getDeclaredMethod(
                "generateCarvers", ChunkAccess.class, Blender.class, NoiseChunk.class, RandomState.class, BiomeManager.class,
                WorldGenRegion.class, MaterialRule.class);
            doFill.setAccessible(true);
            buildSurface.setAccessible(true);
            generateCarvers.setAccessible(true);

            var stub = DumpUtil.serverLevel(ctx, access, dimensionHolder, generator, seed, "featdump");
            serverLevel = stub.level();
            templates = stub.templates();

            List<int[]> chunks = new ArrayList<>();
            boolean forced = args.length > 2 && args[2].startsWith("force:");
            if (forced) {
                String[] parts = args[2].split(":", 3);
                forceName = parts[1];
                chunks = chooseTargets(parts[2].split(","));
            }
            boolean targeted = args.length > 2 && args[2].startsWith("biomes:");
            boolean structs = args.length > 2 && args[2].startsWith("structs:");
            if (structs) {
                String[] parts = args[2].split(":");
                structuresOn = true;
                chunks = structureTargets(parts[1].split(","), Integer.parseInt(parts[2]), Integer.parseInt(parts[3]));
            }
            if (structs) {
                // chunks chosen above
            } else if (forced) {
                // chunks chosen above
            } else if (targeted) {
                chunks = chooseTargets(args[2].substring(7).split(","));
            } else if (args.length > 2) {
                for (String part : args[2].split(";")) {
                    String[] t = part.split(",");
                    chunks.add(new int[] {Integer.parseInt(t[0]), Integer.parseInt(t[1])});
                }
            } else {
                chunks = chooseChunks(dim);
            }
            ByteArrayOutputStream bin = new ByteArrayOutputStream();
            long t0 = System.nanoTime();
            int done = 0;
            for (int[] c : chunks) {
                try {
                    bin.write(decorate(c[0], c[1]));
                    done++;
                } catch (Throwable t) {
                    DumpUtil.log("chunk " + c[0] + "," + c[1] + " failed " + t);
                }
            }
            String suffix = dim + "_" + seed + (structs ? "_s" : forced ? "_f" : targeted ? "_t" : args.length > 2 ? "_only" : "");
            Path dir = Path.of("oracle", "worldgen");
            Files.createDirectories(dir);
            Files.write(dir.resolve("features_" + suffix + ".bin"), bin.toByteArray());
            DumpUtil.log("features " + suffix + " chunks=" + done + " ms=" + (System.nanoTime() - t0) / 1_000_000);
        }
    }

    private static net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager templates;
    private static boolean structuresOn;
    private static final Map<Long, List<Started>> STARTS = new HashMap<>();

    private record Started(String id, net.minecraft.world.level.levelgen.structure.Structure structure,
        net.minecraft.world.level.levelgen.structure.StructureStart start) {
    }

    // Starts of every structure chunk in a square, selected like the vanilla structure start status.
    private static void computeStarts(int minX, int minZ, int maxX, int maxZ) throws Exception {
        var state = net.minecraft.world.level.chunk.ChunkGeneratorStructureState.createForNormal(
            rs, seed, new ChunkPos(0, 0), biomeSource, access.lookupOrThrow(Registries.STRUCTURE_SET));
        Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
        LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
        ResourceKey<net.minecraft.world.level.Level> levelKey = dimMinY < 0 ? net.minecraft.world.level.Level.OVERWORLD
            : biomeSource instanceof TheEndBiomeSource ? net.minecraft.world.level.Level.END : net.minecraft.world.level.Level.NETHER;
        for (int cx = minX; cx <= maxX; cx++) {
            for (int cz = minZ; cz <= maxZ; cz++) {
                if (STARTS.containsKey(DumpUtil.chunkKey(cx, cz))) {
                    continue;
                }
                STARTS.put(DumpUtil.chunkKey(cx, cz), new ArrayList<>());
                for (Holder<net.minecraft.world.level.levelgen.structure.StructureSet> set : state.possibleStructureSets()) {
                    var placement = set.value().placement();
                    var structures = set.value().structures();
                    if (!placement.isStructureChunk(state, cx, cz)) {
                        continue;
                    }
                    List<net.minecraft.world.level.levelgen.structure.StructureSet.StructureSelectionEntry> options = new ArrayList<>(structures);
                    int total = 0;
                    for (var o : options) {
                        total += o.weight();
                    }
                    net.minecraft.world.level.levelgen.WorldgenRandom random = new net.minecraft.world.level.levelgen.WorldgenRandom(
                        new net.minecraft.world.level.levelgen.LegacyRandomSource(0L));
                    random.setLargeFeatureSeed(seed, cx, cz);
                    if (structures.size() == 1) {
                        addStart(structures.get(0), levelKey, climate, cx, cz, accessor);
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
                        if (addStart(selected, levelKey, climate, cx, cz, accessor)) {
                            break;
                        }
                        options.remove(index);
                        total -= selected.weight();
                    }
                }
            }
        }
    }

    private static boolean addStart(net.minecraft.world.level.levelgen.structure.StructureSet.StructureSelectionEntry entry,
        ResourceKey<net.minecraft.world.level.Level> level, Climate.Sampler climate, int cx, int cz, LevelHeightAccessor accessor) {
        var structure = entry.structure().value();
        var start = structure.generate(entry.structure(), level, access, generator, biomeSource, climate, rs, templates, seed,
            new ChunkPos(cx, cz), 0, accessor, structure.biomes()::contains);
        if (!start.isValid()) {
            return false;
        }
        String id = entry.structure().unwrapKey().get().identifier().toString();
        STARTS.get(DumpUtil.chunkKey(cx, cz)).add(new Started(id, structure, start));
        return true;
    }

    // Starts whose box reaches a chunk, in chunk order.
    private static List<Started> referencing(int cx, int cz) {
        List<Started> out = new ArrayList<>();
        for (int dx = -8; dx <= 8; dx++) {
            for (int dz = -8; dz <= 8; dz++) {
                List<Started> l = STARTS.get(DumpUtil.chunkKey(cx + dx, cz + dz));
                if (l == null) {
                    continue;
                }
                for (Started st : l) {
                    if (st.start().getBoundingBox().intersects(cx * 16, cz * 16, cx * 16 + 15, cz * 16 + 15)) {
                        out.add(st);
                    }
                }
            }
        }
        return out;
    }

    // Same logic as Beardifier.forStructuresInChunk over the computed starts.
    private static net.minecraft.world.level.levelgen.Beardifier beardifierFor(int cx, int cz) {
        var chunkPos = new ChunkPos(cx, cz);
        List<net.minecraft.world.level.levelgen.Beardifier.Rigid> rigids = new ArrayList<>();
        List<net.minecraft.world.level.levelgen.structure.pools.JigsawJunction> junctions = new ArrayList<>();
        net.minecraft.world.level.levelgen.structure.BoundingBox any = null;
        int minX = chunkPos.getMinBlockX();
        int minZ = chunkPos.getMinBlockZ();
        for (Started st : referencing(cx, cz)) {
            var adj = st.start().getStructure().terrainAdaptation();
            if (adj == net.minecraft.world.level.levelgen.structure.TerrainAdjustment.NONE) {
                continue;
            }
            for (var piece : st.start().getPieces()) {
                if (!piece.isCloseToChunk(chunkPos, 12)) {
                    continue;
                }
                if (piece instanceof net.minecraft.world.level.levelgen.structure.PoolElementStructurePiece pool) {
                    if (pool.getElement().getProjection() == net.minecraft.world.level.levelgen.structure.pools.StructureTemplatePool.Projection.RIGID) {
                        rigids.add(new net.minecraft.world.level.levelgen.Beardifier.Rigid(pool.getBoundingBox(), adj, pool.getGroundLevelDelta()));
                        any = any == null ? piece.getBoundingBox() : net.minecraft.world.level.levelgen.structure.BoundingBox.encapsulating(any, piece.getBoundingBox());
                    }
                    for (var j : pool.getJunctions()) {
                        int jx = j.getSourceX();
                        int jz = j.getSourceZ();
                        if (jx > minX - 12 && jz > minZ - 12 && jx < minX + 15 + 12 && jz < minZ + 15 + 12) {
                            junctions.add(j);
                            var jb = new net.minecraft.world.level.levelgen.structure.BoundingBox(new BlockPos(jx, j.getSourceGroundY(), jz));
                            any = any == null ? jb : net.minecraft.world.level.levelgen.structure.BoundingBox.encapsulating(any, jb);
                        }
                    }
                } else {
                    rigids.add(new net.minecraft.world.level.levelgen.Beardifier.Rigid(piece.getBoundingBox(), adj, 0));
                    any = any == null ? piece.getBoundingBox() : net.minecraft.world.level.levelgen.structure.BoundingBox.encapsulating(any, piece.getBoundingBox());
                }
            }
        }
        if (any == null) {
            return net.minecraft.world.level.levelgen.Beardifier.EMPTY;
        }
        return new net.minecraft.world.level.levelgen.Beardifier(List.copyOf(rigids), List.copyOf(junctions), any.inflatedBy(24));
    }

    // Chunks with a piece of each named structure, spread over the searched area.
    private static List<int[]> structureTargets(String[] names, int radius, int limit) throws Exception {
        computeStarts(-radius, -radius, radius, radius);
        List<int[]> out = new ArrayList<>();
        Set<Long> taken = new LinkedHashSet<>();
        for (String name : names) {
            String full = name.contains(":") ? name : "minecraft:" + name;
            List<int[]> cand = new ArrayList<>();
            for (int cx = -radius + 9; cx < radius - 9; cx++) {
                for (int cz = -radius + 9; cz < radius - 9; cz++) {
                    for (Started st : referencing(cx, cz)) {
                        if (!st.id().equals(full)) {
                            continue;
                        }
                        for (var piece : st.start().getPieces()) {
                            if (piece.getBoundingBox().intersects(cx * 16, cz * 16, cx * 16 + 15, cz * 16 + 15)) {
                                cand.add(new int[] {cx, cz});
                                break;
                            }
                        }
                        break;
                    }
                }
            }
            int n = Math.min(limit, cand.size());
            for (int k = 0; k < n; k++) {
                int[] c = cand.get((int) ((long) k * cand.size() / n));
                if (taken.add(DumpUtil.chunkKey(c[0], c[1]))) {
                    out.add(c);
                    DumpUtil.log("target " + full + " at " + c[0] + "," + c[1]);
                }
            }
            if (n == 0) {
                DumpUtil.log("target " + full + " not found");
            }
        }
        return out;
    }

    private static final Map<Long, ProtoChunk> BIOME_ONLY = new HashMap<>();

    private static ProtoChunk terrainBiomesOnly(int cx, int cz) {
        long key = ((long) cx << 32) ^ (cz & 0xffffffffL);
        return BIOME_ONLY.computeIfAbsent(key, k -> {
            int quartsY = QuartPos.fromBlock(dimHeight);
            int baseQy = QuartPos.fromBlock(dimMinY);
            Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
            BiomeResolver r = biomeSource.createResolverForChunk(climate, cx * 4, baseQy, cz * 4, 4, quartsY, 4);
            LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
            ProtoChunk pc = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, accessor, containers, null);
            pc.fillBiomesFromNoise(r);
            pc.setPersistedStatus(ChunkStatus.BIOMES);
            return pc;
        });
    }

    private static BiomeResolver stored() {
        return (qx, qy, qz) -> terrainBiomesOnly(qx >> 2, qz >> 2).getNoiseBiome(qx, qy, qz);
    }

    // Builds a fresh terrain chunk with noise, surface and carvers like the vanilla terrain status.
    private static ProtoChunk buildTerrain(int cx, int cz) throws Exception {
        LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
        ProtoChunk chunk = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, accessor, containers, null);
        Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
        chunk.fillBiomesFromNoise(biomeSource.createResolverForChunk(climate, cx * 4, QuartPos.fromBlock(dimMinY), cz * 4, 4, QuartPos.fromBlock(dimHeight), 4));
        chunk.setPersistedStatus(ChunkStatus.BIOMES);
        NoiseSettings ns = settings.noiseSettings().clampToHeightAccessor(accessor);
        DensityVolume volume = new DensityVolume(16, ns.height(), 16, cx * 16, ns.minY(), cz * 16);
        BiomeManager biomeManager = new BiomeManager(stored(), BiomeManager.obfuscateSeed(seed));
        MaterialRule rule = settings.materialRule().value();
        try (NoiseChunk nc = new NoiseChunk(rs, structuresOn ? beardifierFor(cx, cz) : null, settings, fluidPicker, Blender.empty(), volume)) {
            doFill.invoke(generator, nc, chunk);
            buildSurface.invoke(generator, chunk, nc, rs, biomeManager, null, rule);
            generateCarvers.invoke(generator, chunk, Blender.empty(), nc, rs, biomeManager, null, rule);
        }
        Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
        chunk.setPersistedStatus(ChunkStatus.TERRAIN);
        return chunk;
    }

    private static byte[] decorate(int cx, int cz) throws Exception {
        ProtoChunk[] chunks = new ProtoChunk[9];
        short[][] before = new short[9][];
        for (int dx = -1; dx <= 1; dx++) {
            for (int dz = -1; dz <= 1; dz++) {
                ProtoChunk c = buildTerrain(cx + dx, cz + dz);
                int i = (dx + 1) * 3 + (dz + 1);
                chunks[i] = c;
                before[i] = snapshot(c);
            }
        }
        int radius = structuresOn ? 8 : 1;
        Map<Long, ProtoChunk> grid = new HashMap<>();
        for (int dx = -radius; dx <= radius; dx++) {
            for (int dz = -radius; dz <= radius; dz++) {
                if (Math.abs(dx) <= 1 && Math.abs(dz) <= 1) {
                    grid.put(DumpUtil.chunkKey(cx + dx, cz + dz), chunks[(dx + 1) * 3 + (dz + 1)]);
                } else {
                    LevelHeightAccessor acc = LevelHeightAccessor.create(dimMinY, dimHeight);
                    grid.put(DumpUtil.chunkKey(cx + dx, cz + dz), new ProtoChunk(new ChunkPos(cx + dx, cz + dz), UpgradeData.EMPTY, acc, containers, null));
                }
            }
        }
        if (structuresOn) {
            for (int dx = -radius - 8; dx <= radius + 8; dx++) {
                for (int dz = -radius - 8; dz <= radius + 8; dz++) {
                    List<Started> here = STARTS.get(DumpUtil.chunkKey(cx + dx, cz + dz));
                    if (here == null) {
                        continue;
                    }
                    for (Started st : here) {
                        ProtoChunk own = grid.get(DumpUtil.chunkKey(cx + dx, cz + dz));
                        if (own != null) {
                            own.setStartForStructure(st.structure(), st.start());
                        }
                        for (var e : grid.entrySet()) {
                            ProtoChunk target = e.getValue();
                            int tx = target.getPos().x();
                            int tz = target.getPos().z();
                            if (st.start().getBoundingBox().intersects(tx * 16, tz * 16, tx * 16 + 15, tz * 16 + 15)) {
                                target.addReferenceForStructure(st.structure(), new ChunkPos(cx + dx, cz + dz).pack());
                            }
                        }
                    }
                }
            }
        }
        StaticCache2D<ChunkAccess> cache = StaticCache2D.create(cx, cz, radius, (x, z) -> grid.get(DumpUtil.chunkKey(x, z)));
        ProtoChunk center = chunks[4];
        WorldGenRegion region = DumpUtil.alloc(WorldGenRegion.class);
        ChunkStep step = ChunkPyramid.GENERATION_PYRAMID.getStepTo(ChunkStatus.FEATURES);
        DumpUtil.set(region, "cache", cache);
        DumpUtil.set(region, "center", center);
        DumpUtil.set(region, "level", serverLevel);
        DumpUtil.setLong(region, "seed", seed);
        DumpUtil.set(region, "random", rs.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random")).at(new BlockPos(cx * 16, 0, cz * 16)));
        DumpUtil.set(region, "dimensionType", dimensionType);
        BiomeResolver self = (qx, qy, qz) -> region.getNoiseBiome(qx, qy, qz);
        DumpUtil.set(region, "biomeManager", new BiomeManager(region, BiomeManager.obfuscateSeed(seed)));
        DumpUtil.set(region, "generatingStep", step);
        Object levelData = java.lang.reflect.Proxy.newProxyInstance(
            FeatureDump.class.getClassLoader(), new Class<?>[] {net.minecraft.world.level.storage.LevelData.class},
            (proxy, method, a) -> {
                Class<?> rt = method.getReturnType();
                if (rt == long.class) {
                    return 0L;
                } else if (rt == int.class) {
                    return 0;
                } else if (rt == boolean.class) {
                    return false;
                } else if (rt == float.class) {
                    return 0f;
                } else if (rt == net.minecraft.world.Difficulty.class) {
                    return net.minecraft.world.Difficulty.NORMAL;
                }
                return null;
            });
        DumpUtil.set(region, "levelData", levelData);
        if (structuresOn) {
            Object sld = java.lang.reflect.Proxy.newProxyInstance(
                FeatureDump.class.getClassLoader(), new Class<?>[] {net.minecraft.world.level.storage.ServerLevelData.class},
                (px, mm, ar) -> {
                    if (mm.getName().equals("getDifficulty")) {
                        return net.minecraft.world.Difficulty.NORMAL;
                    }
                    Class<?> rt = mm.getReturnType();
                    if (rt == long.class) {
                        return 0L;
                    } else if (rt == int.class) {
                        return 0;
                    } else if (rt == boolean.class) {
                        return false;
                    } else if (rt == float.class) {
                        return 0f;
                    }
                    return null;
                });
            DumpUtil.set(serverLevel, "levelData", sld);
            DumpUtil.set(serverLevel, "serverLevelData", sld);
            DumpUtil.set(region, "environmentAttributes", net.minecraft.world.attribute.EnvironmentAttributeSystem.builder().addStaticLayers(region).build());
        }
        DumpUtil.set(region, "subTickCount", new java.util.concurrent.atomic.AtomicLong());
        DumpUtil.set(region, "blockTicks", new net.minecraft.world.ticks.WorldGenTickAccess<Block>(pos -> region.getChunk(pos).getBlockTicks()));
        DumpUtil.set(region, "fluidTicks", new net.minecraft.world.ticks.WorldGenTickAccess<net.minecraft.world.level.material.Fluid>(pos -> region.getChunk(pos).getFluidTicks()));
        DumpUtil.setInt(region, "centerChunkX", cx);
        DumpUtil.setInt(region, "centerChunkZ", cz);
        DumpUtil.setInt(region, "writeRadius", step.blockStateWriteRadius());
        StructureManager sm = DumpUtil.alloc(StructureManager.class);
        DumpUtil.set(sm, "worldOptions", new net.minecraft.world.level.levelgen.WorldOptions(seed, structuresOn, false));
        DumpUtil.set(sm, "level", region);
        if (forceName != null) {
            var pf = region.registryAccess().lookupOrThrow(Registries.PLACED_FEATURE)
                .getOrThrow(ResourceKey.create(Registries.PLACED_FEATURE, Identifier.withDefaultNamespace(forceName))).value();
            net.minecraft.world.level.levelgen.WorldgenRandom wr = new net.minecraft.world.level.levelgen.WorldgenRandom(
                new net.minecraft.world.level.levelgen.XoroshiroRandomSource(0L));
            long ds = wr.setDecorationSeed(seed, cx * 16, cz * 16);
            wr.setFeatureSeed(ds, 0, 0);
            int fx = cx * 16 + 8;
            int fz = cz * 16 + 8;
            int fy = region.getHeight(Heightmap.Types.WORLD_SURFACE_WG, fx, fz);
            pf.feature().value().place(region, generator, wr, new BlockPos(fx, fy, fz));
        } else {
            generator.applyBiomeDecoration(region, center, sm);
        }
        // Sparse diff of every block changed in the region.
        ByteArrayOutputStream diff = new ByteArrayOutputStream();
        ByteBuffer buf = ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN);
        int count = 0;
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        for (int i = 0; i < 9; i++) {
            ProtoChunk c = chunks[i];
            int ox = c.getPos().x() * 16;
            int oz = c.getPos().z() * 16;
            short[] now = snapshot(c);
            for (int k = 0; k < now.length; k++) {
                if (now[k] != before[i][k]) {
                    int x = k & 15;
                    int z = (k >> 4) & 15;
                    int y = k >> 8;
                    buf.clear();
                    buf.putInt(ox + x).putShort((short) (dimMinY + y)).putInt(oz + z).putShort(now[k]);
                    diff.write(buf.array(), 0, 12);
                    count++;
                }
            }
        }
        ByteBuffer head = ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN);
        head.putInt(cx).putInt(cz).putInt(count);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(head.array());
        out.write(diff.toByteArray());
        return out.toByteArray();
    }

    private static short[] snapshot(ProtoChunk c) {
        short[] out = new short[dimHeight * 256];
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        int ox = c.getPos().x() * 16;
        int oz = c.getPos().z() * 16;
        for (int y = 0; y < dimHeight; y++) {
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    out[(y * 16 + z) * 16 + x] = (short) Block.BLOCK_STATE_REGISTRY.getId(c.getBlockState(p.set(ox + x, dimMinY + y, oz + z)));
                }
            }
        }
        return out;
    }

    private static List<int[]> chooseTargets(String[] names) {
        int[] ys = dimMinY < 0 ? new int[] {68, 100, 64, -40, -20, 20, 0} : new int[] {64};
        return DumpUtil.chooseTargets(biomeSource, rs, ys, names);
    }

    private static List<int[]> chooseChunks(String dim) {
        int[] ys;
        int range;
        int step;
        int cap;
        int max;
        int min;
        switch (dim) {
            case "overworld" -> {
                ys = new int[] {-56, -40, -20, 16, 62, 70, 100, 140};
                range = 90;
                step = 3;
                cap = 2;
                max = 36;
                min = 32;
            }
            case "nether" -> {
                ys = new int[] {20, 40, 64, 100};
                range = 60;
                step = 3;
                cap = 3;
                max = 12;
                min = 8;
            }
            default -> {
                ys = new int[] {64};
                range = 120;
                step = 4;
                cap = 3;
                max = 12;
                min = 8;
            }
        }
        return DumpUtil.sampleChunks(biomeSource, rs, ys, range, step, cap, max, min);
    }
}
