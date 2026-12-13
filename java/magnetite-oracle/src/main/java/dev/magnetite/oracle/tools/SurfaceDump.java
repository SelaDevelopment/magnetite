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
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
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
import net.minecraft.world.level.chunk.status.ChunkStatus;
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

/** Dumps chunk blocks after the surface stage and after the carver stage. */
public final class SurfaceDump {
    private SurfaceDump() {}

    private static NoiseBasedChunkGenerator generator;
    private static RandomState rs;
    private static NoiseGeneratorSettings settings;
    private static Aquifer.FluidPicker fluidPicker;
    private static BiomeSource biomeSource;
    private static PalettedContainerFactory containers;
    private static int dimMinY;
    private static int dimHeight;
    private static long seed;
    private static Method doFill;
    private static Method buildSurface;
    private static Method generateCarvers;
    private static final Map<Long, ProtoChunk> BIOME_CHUNKS = new HashMap<>();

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
            RegistryAccess access = ctx.registries().compositeAccess();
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

            doFill = NoiseBasedChunkGenerator.class.getDeclaredMethod("doFill", NoiseChunk.class, ChunkAccess.class);
            buildSurface = NoiseBasedChunkGenerator.class.getDeclaredMethod(
                "buildSurface", ChunkAccess.class, NoiseChunk.class, RandomState.class, BiomeManager.class, Set.class, MaterialRule.class);
            generateCarvers = NoiseBasedChunkGenerator.class.getDeclaredMethod(
                "generateCarvers", ChunkAccess.class, Blender.class, NoiseChunk.class, RandomState.class, BiomeManager.class,
                WorldGenRegion.class, MaterialRule.class);
            doFill.setAccessible(true);
            buildSurface.setAccessible(true);
            generateCarvers.setAccessible(true);

            List<int[]> chunks = new ArrayList<>();
            if (args.length > 2) {
                for (String part : args[2].split(";")) {
                    String[] t = part.split(",");
                    chunks.add(new int[] {Integer.parseInt(t[0]), Integer.parseInt(t[1])});
                }
            } else {
                chunks = chooseChunks(dim);
            }
            ByteArrayOutputStream surfaceBin = new ByteArrayOutputStream();
            ByteArrayOutputStream carvedBin = new ByteArrayOutputStream();
            for (int[] c : chunks) {
                surfaceBin.write(generate(c[0], c[1], false));
                carvedBin.write(generate(c[0], c[1], true));
            }
            String suffix = dim + "_" + seed + (args.length > 2 ? "_only" : "");
            Path dir = Path.of("oracle", "worldgen");
            Files.createDirectories(dir);
            Files.write(dir.resolve("surface_" + suffix + ".bin"), surfaceBin.toByteArray());
            Files.write(dir.resolve("carved_" + suffix + ".bin"), carvedBin.toByteArray());
            DumpUtil.log("surface " + suffix + " chunks=" + chunks.size());
        }
    }

    private static ProtoChunk biomeChunk(int cx, int cz) {
        long key = ((long) cx << 32) ^ (cz & 0xffffffffL);
        return BIOME_CHUNKS.computeIfAbsent(key, k -> {
            int quartsY = QuartPos.fromBlock(dimHeight);
            int baseQy = QuartPos.fromBlock(dimMinY);
            Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
            BiomeResolver r = biomeSource.createResolverForChunk(climate, cx * 4, baseQy, cz * 4, 4, quartsY, 4);
            ProtoChunk pc = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, LevelHeightAccessor.create(dimMinY, dimHeight), containers, null);
            pc.fillBiomesFromNoise(r);
            pc.setPersistedStatus(ChunkStatus.BIOMES);
            return pc;
        });
    }

    private static BiomeResolver stored() {
        return (qx, qy, qz) -> biomeChunk(qx >> 2, qz >> 2).getNoiseBiome(qx, qy, qz);
    }

    private static byte[] generate(int cx, int cz, boolean carvers) throws Exception {
        LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
        ProtoChunk chunk = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, accessor, containers, null);
        NoiseSettings ns = settings.noiseSettings().clampToHeightAccessor(accessor);
        DensityVolume volume = new DensityVolume(16, ns.height(), 16, cx * 16, ns.minY(), cz * 16);
        biomeChunk(cx, cz);
        for (int dx = -1; dx <= 1; dx++) {
            for (int dz = -1; dz <= 1; dz++) {
                biomeChunk(cx + dx, cz + dz);
            }
        }
        BiomeManager biomeManager = new BiomeManager(stored(), BiomeManager.obfuscateSeed(seed));
        MaterialRule rule = settings.materialRule().value();
        try (NoiseChunk nc = new NoiseChunk(rs, null, settings, fluidPicker, Blender.empty(), volume)) {
            doFill.invoke(generator, nc, chunk);
            buildSurface.invoke(generator, chunk, nc, rs, biomeManager, null, rule);
            if (carvers) {
                generateCarvers.invoke(generator, chunk, Blender.empty(), nc, rs, biomeManager, null, rule);
            }
        }
        ByteBuffer rec = ByteBuffer.allocate(8 + dimHeight * 256 * 2 + 512 * 2).order(ByteOrder.LITTLE_ENDIAN);
        rec.putInt(cx).putInt(cz);
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        for (int y = 0; y < dimHeight; y++) {
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    int id = Block.BLOCK_STATE_REGISTRY.getId(chunk.getBlockState(p.set(cx * 16 + x, dimMinY + y, cz * 16 + z)));
                    rec.putShort((short) id);
                }
            }
        }
        for (Heightmap.Types t : new Heightmap.Types[] {Heightmap.Types.WORLD_SURFACE_WG, Heightmap.Types.OCEAN_FLOOR_WG}) {
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    rec.putShort((short) (chunk.getHeight(t, x, z) + 1));
                }
            }
        }
        return rec.array();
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
                cap = 3;
                max = 96;
                min = 72;
            }
            case "nether" -> {
                ys = new int[] {20, 40, 64, 100};
                range = 60;
                step = 3;
                cap = 4;
                max = 32;
                min = 24;
            }
            default -> {
                ys = new int[] {64};
                range = 120;
                step = 4;
                cap = 5;
                max = 32;
                min = 24;
            }
        }
        return DumpUtil.sampleChunks(biomeSource, rs, ys, range, step, cap, max, min);
    }
}
