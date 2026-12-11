package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.QuartPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.SectionPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.util.StaticCache2D;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.biome.BiomeResolver;
import net.minecraft.world.level.biome.BiomeSource;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.DataLayer;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.LightChunk;
import net.minecraft.world.level.chunk.LightChunkGetter;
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
import net.minecraft.world.level.lighting.LevelLightEngine;

/** Runs vanilla light on five by five decorated chunks, lighting the center square, and dumps it. */
public final class LightDump {
    private LightDump() {}

    private static final int MIN_Y = -64;
    private static final int HEIGHT = 384;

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
    private static long seed;
    private static Method doFill;
    private static Method buildSurface;
    private static Method generateCarvers;
    private static final Map<Long, ProtoChunk> BIOME_ONLY = new HashMap<>();

    /** Entry point. */
    @SuppressWarnings("unchecked")
    public static void run(String[] args) throws Exception {
        seed = args.length > 0 ? Long.parseLong(args[0]) : 12345L;
        try (VanillaContext ctx = VanillaContext.load()) {
            access = ctx.registries().compositeAccess();
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            Holder<NoiseGeneratorSettings> settingsHolder = access.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace("overworld")));
            settings = settingsHolder.value();
            Holder<MultiNoiseBiomeSourceParameterList> preset = access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
            biomeSource = MultiNoiseBiomeSource.createFromPreset(preset);
            generator = new NoiseBasedChunkGenerator(biomeSource, settingsHolder);
            Field fluidField = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker");
            fluidField.setAccessible(true);
            fluidPicker = ((Supplier<Aquifer.FluidPicker>) fluidField.get(generator)).get();
            rs = RandomState.create(noises, seed, settings);
            containers = PalettedContainerFactory.create(access);
            dimensionHolder = access.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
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
            serverLevel = DumpUtil.serverLevel(ctx, access, dimensionHolder, generator, seed, "lightdump").level();

            List<int[]> centers = new ArrayList<>();
            if (args.length > 1 && args[1].startsWith("biomes:")) {
                centers = chooseTargets(args[1].substring(7).split(","));
            } else if (args.length > 1) {
                for (String part : args[1].split(";")) {
                    String[] t = part.split(",");
                    centers.add(new int[] {Integer.parseInt(t[0]), Integer.parseInt(t[1])});
                }
            } else {
                centers.add(new int[] {0, 0});
            }
            Path dir = Path.of("oracle", "light");
            Files.createDirectories(dir);
            for (int[] c : centers) {
                long t0 = System.nanoTime();
                try {
                    byte[] out = dumpArea(c[0], c[1]);
                    Path file = dir.resolve("light_" + seed + "_" + c[0] + "_" + c[1] + ".bin");
                    Files.write(file, out);
                    DumpUtil.log("light " + file + " ms=" + (System.nanoTime() - t0) / 1_000_000);
                } catch (Throwable t) {
                    DumpUtil.log("area " + c[0] + "," + c[1] + " failed " + t);
                }
            }
        }
    }

    private static ProtoChunk terrainBiomesOnly(int cx, int cz) {
        return BIOME_ONLY.computeIfAbsent(DumpUtil.chunkKey(cx, cz), k -> {
            Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
            BiomeResolver r = biomeSource.createResolverForChunk(
                climate, cx * 4, QuartPos.fromBlock(MIN_Y), cz * 4, 4, QuartPos.fromBlock(HEIGHT), 4);
            ProtoChunk pc = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, LevelHeightAccessor.create(MIN_Y, HEIGHT), containers, null);
            pc.fillBiomesFromNoise(r);
            pc.setPersistedStatus(ChunkStatus.BIOMES);
            return pc;
        });
    }

    // Noise, surface and carvers like the vanilla terrain status.
    private static ProtoChunk buildTerrain(int cx, int cz) throws Exception {
        LevelHeightAccessor accessor = LevelHeightAccessor.create(MIN_Y, HEIGHT);
        ProtoChunk chunk = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, accessor, containers, null);
        Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
        chunk.fillBiomesFromNoise(biomeSource.createResolverForChunk(
            climate, cx * 4, QuartPos.fromBlock(MIN_Y), cz * 4, 4, QuartPos.fromBlock(HEIGHT), 4));
        chunk.setPersistedStatus(ChunkStatus.BIOMES);
        NoiseSettings ns = settings.noiseSettings().clampToHeightAccessor(accessor);
        DensityVolume volume = new DensityVolume(16, ns.height(), 16, cx * 16, ns.minY(), cz * 16);
        BiomeResolver stored = (qx, qy, qz) -> terrainBiomesOnly(qx >> 2, qz >> 2).getNoiseBiome(qx, qy, qz);
        BiomeManager biomeManager = new BiomeManager(stored, BiomeManager.obfuscateSeed(seed));
        MaterialRule rule = settings.materialRule().value();
        try (NoiseChunk nc = new NoiseChunk(rs, null, settings, fluidPicker, Blender.empty(), volume)) {
            doFill.invoke(generator, nc, chunk);
            buildSurface.invoke(generator, chunk, nc, rs, biomeManager, null, rule);
            generateCarvers.invoke(generator, chunk, Blender.empty(), nc, rs, biomeManager, null, rule);
        }
        Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
        chunk.setPersistedStatus(ChunkStatus.TERRAIN);
        return chunk;
    }

    // Decorates one chunk with features, writing into the shared neighbour chunks.
    private static void decorate(Map<Long, ProtoChunk> terrain, int cx, int cz) throws Exception {
        StaticCache2D<ChunkAccess> cache = StaticCache2D.create(cx, cz, 1, (x, z) -> terrain.get(DumpUtil.chunkKey(x, z)));
        ProtoChunk center = terrain.get(DumpUtil.chunkKey(cx, cz));
        WorldGenRegion region = DumpUtil.alloc(WorldGenRegion.class);
        ChunkStep step = ChunkPyramid.GENERATION_PYRAMID.getStepTo(ChunkStatus.FEATURES);
        DumpUtil.set(region, "cache", cache);
        DumpUtil.set(region, "center", center);
        DumpUtil.set(region, "level", serverLevel);
        DumpUtil.setLong(region, "seed", seed);
        DumpUtil.set(region, "random", rs.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random"))
            .at(new BlockPos(cx * 16, 0, cz * 16)));
        DumpUtil.set(region, "dimensionType", dimensionType);
        DumpUtil.set(region, "biomeManager", new BiomeManager(region, BiomeManager.obfuscateSeed(seed)));
        DumpUtil.set(region, "generatingStep", step);
        Object levelData = java.lang.reflect.Proxy.newProxyInstance(
            LightDump.class.getClassLoader(), new Class<?>[] {net.minecraft.world.level.storage.LevelData.class},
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
                }
                return null;
            });
        DumpUtil.set(region, "levelData", levelData);
        DumpUtil.set(region, "subTickCount", new java.util.concurrent.atomic.AtomicLong());
        DumpUtil.set(region, "blockTicks", new net.minecraft.world.ticks.WorldGenTickAccess<Block>(pos -> region.getChunk(pos).getBlockTicks()));
        DumpUtil.set(region, "fluidTicks", new net.minecraft.world.ticks.WorldGenTickAccess<net.minecraft.world.level.material.Fluid>(
            pos -> region.getChunk(pos).getFluidTicks()));
        DumpUtil.setInt(region, "centerChunkX", cx);
        DumpUtil.setInt(region, "centerChunkZ", cz);
        DumpUtil.setInt(region, "writeRadius", step.blockStateWriteRadius());
        StructureManager sm = DumpUtil.alloc(StructureManager.class);
        DumpUtil.set(sm, "worldOptions", new net.minecraft.world.level.levelgen.WorldOptions(seed, false, false));
        generator.applyBiomeDecoration(region, center, sm);
    }

    // Builds the area, runs vanilla light and returns the dump.
    private static byte[] dumpArea(int cx0, int cz0) throws Exception {
        Map<Long, ProtoChunk> terrain = new HashMap<>();
        for (int dz = -3; dz <= 3; dz++) {
            for (int dx = -3; dx <= 3; dx++) {
                terrain.put(DumpUtil.chunkKey(cx0 + dx, cz0 + dz), buildTerrain(cx0 + dx, cz0 + dz));
            }
        }
        for (int dz = -2; dz <= 2; dz++) {
            for (int dx = -2; dx <= 2; dx++) {
                decorate(terrain, cx0 + dx, cz0 + dz);
            }
        }
        Map<Long, ProtoChunk> area = new HashMap<>();
        for (int dz = -2; dz <= 2; dz++) {
            for (int dx = -2; dx <= 2; dx++) {
                area.put(DumpUtil.chunkKey(cx0 + dx, cz0 + dz), terrain.get(DumpUtil.chunkKey(cx0 + dx, cz0 + dz)));
            }
        }
        ProtoChunk any = area.get(DumpUtil.chunkKey(cx0, cz0));
        LightChunkGetter getter = new LightChunkGetter() {
            @Override
            public LightChunk getChunkForLighting(int x, int z) {
                return area.get(DumpUtil.chunkKey(x, z));
            }

            @Override
            public BlockGetter getLevel() {
                return any;
            }
        };
        LevelLightEngine light = new LevelLightEngine(getter, true, true);
        // Initialize light for every chunk like the threaded engine, then light the center square.
        for (int dz = -2; dz <= 2; dz++) {
            for (int dx = -2; dx <= 2; dx++) {
                ProtoChunk c = area.get(DumpUtil.chunkKey(cx0 + dx, cz0 + dz));
                c.initializeLightSources();
                LevelChunkSection[] sections = c.getSections();
                for (int i = 0; i < sections.length; i++) {
                    if (!sections[i].hasOnlyAir()) {
                        light.updateSectionStatus(SectionPos.of(c.getPos(), c.getSectionYFromSectionIndex(i)), false);
                    }
                }
                light.setLightEnabled(c.getPos(), false);
                light.retainData(c.getPos(), false);
            }
        }
        for (int dz = -1; dz <= 1; dz++) {
            for (int dx = -1; dx <= 1; dx++) {
                light.propagateLightSources(new ChunkPos(cx0 + dx, cz0 + dz));
            }
        }
        while (light.hasLightWork()) {
            light.runLightUpdates();
        }

        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(bytes);
        out.writeInt(0x4D4C4954);
        out.writeInt(2);
        out.writeLong(seed);
        out.writeInt(cx0);
        out.writeInt(cz0);
        out.writeInt(MIN_Y);
        out.writeInt(HEIGHT);
        out.writeInt(light.getLightSectionCount());
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        for (int dz = -2; dz <= 2; dz++) {
            for (int dx = -2; dx <= 2; dx++) {
                ProtoChunk c = area.get(DumpUtil.chunkKey(cx0 + dx, cz0 + dz));
                int ox = c.getPos().x() * 16;
                int oz = c.getPos().z() * 16;
                for (int y = 0; y < HEIGHT; y++) {
                    for (int z = 0; z < 16; z++) {
                        for (int x = 0; x < 16; x++) {
                            out.writeShort(Block.BLOCK_STATE_REGISTRY.getId(c.getBlockState(p.set(ox + x, MIN_Y + y, oz + z))));
                        }
                    }
                }
                writeLayers(out, light, c);
            }
        }

        // Two rounds of block edits in the center chunk, the second one undoing the first in reverse.
        ProtoChunk center = area.get(DumpUtil.chunkKey(cx0, cz0));
        List<int[]> edits = makeEdits(new java.util.Random(seed * 31 + cx0 * 1_000_003L + cz0), center);
        List<int[]> undo = new ArrayList<>();
        out.writeInt(2);
        for (int round = 0; round < 2; round++) {
            List<int[]> list = round == 0 ? edits : undo;
            List<int[]> done = new ArrayList<>();
            for (int[] e : list) {
                int old = applyEdit(light, center, e);
                done.add(new int[] {e[0], e[1], e[2], old});
            }
            while (light.hasLightWork()) {
                light.runLightUpdates();
            }
            out.writeInt(list.size());
            for (int[] e : list) {
                for (int v : e) {
                    out.writeInt(v);
                }
            }
            for (int dz = -2; dz <= 2; dz++) {
                for (int dx = -2; dx <= 2; dx++) {
                    writeLayers(out, light, area.get(DumpUtil.chunkKey(cx0 + dx, cz0 + dz)));
                }
            }
            if (round == 0) {
                for (int i = done.size() - 1; i >= 0; i--) {
                    undo.add(done.get(i));
                }
            }
        }
        out.flush();
        return bytes.toByteArray();
    }

    private static void writeLayers(DataOutputStream out, LevelLightEngine light, ProtoChunk c) throws Exception {
        for (int i = 0; i < light.getLightSectionCount(); i++) {
            SectionPos sp = SectionPos.of(c.getPos(), light.getMinLightSection() + i);
            writeLayer(out, light.getLayerListener(LightLayer.SKY).getDataLayerData(sp));
            writeLayer(out, light.getLayerListener(LightLayer.BLOCK).getDataLayerData(sp));
        }
    }

    // Random edits in a chunk, half near the surface and some high in the sky.
    private static List<int[]> makeEdits(java.util.Random rnd, ProtoChunk c) {
        net.minecraft.world.level.block.state.BlockState[] palette = {
            net.minecraft.world.level.block.Blocks.AIR.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.AIR.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.STONE.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.GLOWSTONE.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.TORCH.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.OAK_LEAVES.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.WATER.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.LAVA.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.SMOOTH_STONE_SLAB.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.SMOOTH_STONE_SLAB.defaultBlockState()
                .setValue(net.minecraft.world.level.block.SlabBlock.TYPE, net.minecraft.world.level.block.state.properties.SlabType.TOP),
            net.minecraft.world.level.block.Blocks.OAK_STAIRS.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.GLASS.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.SEA_LANTERN.defaultBlockState(),
            net.minecraft.world.level.block.Blocks.ICE.defaultBlockState(),
        };
        int ox = c.getPos().x() * 16;
        int oz = c.getPos().z() * 16;
        List<int[]> out = new ArrayList<>();
        for (int i = 0; i < 64; i++) {
            int x = rnd.nextInt(16);
            int z = rnd.nextInt(16);
            int y;
            int kind = rnd.nextInt(8);
            if (kind < 4) {
                int top = MIN_Y + HEIGHT - 1;
                while (top > MIN_Y && c.getBlockState(new BlockPos(ox + x, top, oz + z)).isAir()) {
                    top--;
                }
                y = top + rnd.nextInt(14) - 8;
            } else if (kind < 7) {
                y = MIN_Y + rnd.nextInt(224);
            } else {
                y = 200 + rnd.nextInt(100);
            }
            var state = palette[rnd.nextInt(palette.length)];
            out.add(new int[] {ox + x, y, oz + z, Block.BLOCK_STATE_REGISTRY.getId(state)});
        }
        return out;
    }

    // Sets a block with the light hooks of a level chunk and returns the old state id.
    private static int applyEdit(LevelLightEngine light, ProtoChunk c, int[] e) {
        BlockPos pos = new BlockPos(e[0], e[1], e[2]);
        var state = Block.BLOCK_STATE_REGISTRY.byId(e[3]);
        var old = c.getBlockState(pos);
        LevelChunkSection section = c.getSection(c.getSectionIndex(e[1]));
        boolean wasEmpty = section.hasOnlyAir();
        if (wasEmpty && state.isAir() || old == state) {
            return Block.BLOCK_STATE_REGISTRY.getId(old);
        }
        section.setBlockState(e[0] & 15, e[1] & 15, e[2] & 15, state);
        boolean isEmpty = section.hasOnlyAir();
        if (wasEmpty != isEmpty) {
            light.updateSectionStatus(SectionPos.of(pos), isEmpty);
        }
        if (net.minecraft.world.level.lighting.LightEngine.hasDifferentLightProperties(old, state)) {
            c.getSkyLightSources().update(c, e[0] & 15, e[1], e[2] & 15);
            light.checkBlock(pos);
        }
        return Block.BLOCK_STATE_REGISTRY.getId(old);
    }

    // Writes a layer as none, empty or its packed bytes, the three forms the light packet tells apart.
    private static void writeLayer(DataOutputStream out, DataLayer layer) throws Exception {
        if (layer == null) {
            out.writeByte(0);
        } else if (layer.isEmpty()) {
            out.writeByte(1);
        } else {
            out.writeByte(2);
            out.write(layer.copy().getData());
        }
    }

    private static List<int[]> chooseTargets(String[] names) {
        return DumpUtil.chooseTargets(biomeSource, rs, new int[] {68, 100, 64, -40, -20, 20, 0}, names);
    }
}
