package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import java.io.ByteArrayOutputStream;
import java.lang.reflect.Field;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Supplier;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.QuartPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeResolver;
import net.minecraft.world.level.biome.BiomeSource;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensitySampler;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.densityfunction.ScopedDensityBuffer;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

/** Dumps noise terrain (no surface, carvers or features), biomes and base heights of chunks. */
public final class TerrainDump {
    private TerrainDump() {}

    /** Entry point. */
    @SuppressWarnings("unchecked")
    public static void run(String[] args) throws Exception {
        String dim = args[0];
        long seed = Long.parseLong(args[1]);
        int dimMinY;
        int dimHeight;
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
        Path dir = Path.of("oracle", "worldgen");
        List<int[]> chunks = new ArrayList<>();
        for (String line : Files.readAllLines(dir.resolve("chunks_" + dim + ".txt"))) {
            line = line.trim();
            if (line.isEmpty()) {
                continue;
            }
            String[] t = line.split("\\s+");
            chunks.add(new int[] {Integer.parseInt(t[0]), Integer.parseInt(t[1])});
        }

        try (VanillaContext ctx = VanillaContext.load()) {
            RegistryAccess access = ctx.registries().compositeAccess();
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            Holder<NoiseGeneratorSettings> settingsHolder = access.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(dim)));
            NoiseGeneratorSettings settings = settingsHolder.value();
            BiomeSource biomeSource;
            if (dim.equals("end")) {
                biomeSource = TheEndBiomeSource.create(access.lookupOrThrow(Registries.BIOME));
            } else {
                Holder<MultiNoiseBiomeSourceParameterList> preset = access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                    .getOrThrow(dim.equals("nether") ? MultiNoiseBiomeSourceParameterLists.NETHER : MultiNoiseBiomeSourceParameterLists.OVERWORLD);
                biomeSource = MultiNoiseBiomeSource.createFromPreset(preset);
            }
            NoiseBasedChunkGenerator generator = new NoiseBasedChunkGenerator(biomeSource, settingsHolder);
            Field fluidField = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker");
            fluidField.setAccessible(true);
            Aquifer.FluidPicker fluidPicker = ((Supplier<Aquifer.FluidPicker>) fluidField.get(generator)).get();

            RandomState rs = RandomState.create(noises, seed, settings);
            NoiseSettings ns = settings.noiseSettings();
            BlockState defaultBlock = settings.defaultBlock();
            LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);

            ByteArrayOutputStream bin = new ByteArrayOutputStream();
            StringBuilder biomesBody = new StringBuilder();
            StringBuilder heights = new StringBuilder();
            Map<String, Integer> names = new LinkedHashMap<>();

            for (int[] c : chunks) {
                int cx = c[0];
                int cz = c[1];
                int minX = cx * 16;
                int minZ = cz * 16;

                // Terrain is doFill without surface rules, carvers or features.
                int h = ns.height();
                ByteBuffer rec = ByteBuffer.allocate(8 + h * 256 * 2).order(ByteOrder.LITTLE_ENDIAN);
                rec.putInt(cx).putInt(cz);
                DensityVolume volume = new DensityVolume(16, h, 16, minX, ns.minY(), minZ);
                short[] ids = new short[h * 256];
                try (NoiseChunk nc = new NoiseChunk(rs, null, settings, fluidPicker, Blender.empty(), volume)) {
                    Aquifer aquifer = nc.aquifer();
                    DensitySampler.Bound finalDensity = nc.cachingSamplers().get(settings.noiseRouter().finalDensity());
                    try (ScopedDensityBuffer buf = finalDensity.sampleVolume(volume)) {
                        for (int z = 0; z < 16; z++) {
                            for (int x = 0; x < 16; x++) {
                                for (int y = h - 1; y >= 0; y--) {
                                    float density = buf.get(volume.indexUnchecked(x, y, z));
                                    BlockState state = aquifer.computeSubstance(volume.blockX(x), volume.blockY(y), volume.blockZ(z), density);
                                    if (state == null) {
                                        state = defaultBlock;
                                    }
                                    int id = Block.BLOCK_STATE_REGISTRY.getId(state);
                                    if (id < 0 || id >= 65536) {
                                        throw new IllegalStateException("state id " + id);
                                    }
                                    ids[(y * 16 + z) * 16 + x] = (short) id;
                                }
                            }
                        }
                    }
                }
                for (short s : ids) {
                    rec.putShort(s);
                }
                bin.write(rec.array());

                // Biomes.
                Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
                int quartMinX = QuartPos.fromBlock(minX);
                int quartMinZ = QuartPos.fromBlock(minZ);
                int baseQy = QuartPos.fromBlock(dimMinY);
                BiomeResolver resolver = biomeSource.createResolverForChunk(
                    climate, quartMinX, baseQy, quartMinZ, 4, QuartPos.fromBlock(dimHeight), 4);
                int quartsY = QuartPos.fromBlock(dimHeight);
                int[] canon = new int[quartsY * 16];
                for (int sectionY = dimMinY / 16; sectionY < (dimMinY + dimHeight) / 16; sectionY++) {
                    int quartMinY = QuartPos.fromSection(sectionY);
                    for (int x = 0; x < 4; x++) {
                        for (int y = 0; y < 4; y++) {
                            for (int z = 0; z < 4; z++) {
                                Holder<Biome> b = resolver.getNoiseBiome(quartMinX + x, quartMinY + y, quartMinZ + z);
                                String name = b.unwrapKey().get().identifier().toString();
                                Integer idx = names.get(name); if (idx == null) { idx = names.size(); names.put(name, idx); }
                                int qy = quartMinY + y - baseQy;
                                canon[(qy * 4 + z) * 4 + x] = idx;
                            }
                        }
                    }
                }
                biomesBody.append("chunk ").append(cx).append(' ').append(cz).append('\n');
                for (int i = 0; i < canon.length; i++) {
                    if (i > 0) {
                        biomesBody.append(' ');
                    }
                    biomesBody.append(canon[i]);
                }
                biomesBody.append('\n');

                // Heights.
                int[][] cols = {{minX + 3, minZ + 12}, {minX, minZ}, {minX + 15, minZ + 15}, {minX + 8, minZ + 5}};
                for (int[] col : cols) {
                    int ws = generator.getBaseHeight(col[0], col[1], Heightmap.Types.WORLD_SURFACE_WG, accessor, rs);
                    int of = generator.getBaseHeight(col[0], col[1], Heightmap.Types.OCEAN_FLOOR_WG, accessor, rs);
                    heights.append(col[0]).append(' ').append(col[1]).append(' ').append(ws).append(' ').append(of).append('\n');
                }
            }

            String suffix = dim + "_" + seed;
            Files.write(dir.resolve("terrain_" + suffix + ".bin"), bin.toByteArray());
            StringBuilder head = new StringBuilder();
            head.append("dim_min_y ").append(dimMinY).append(" height ").append(dimHeight).append('\n');
            head.append("names ").append(names.size()).append('\n');
            for (String n : names.keySet()) {
                head.append(n).append('\n');
            }
            head.append(biomesBody);
            Files.write(dir.resolve("biomes_" + suffix + ".txt"), head.toString().getBytes(StandardCharsets.UTF_8));
            Files.write(dir.resolve("heights_" + suffix + ".txt"), heights.toString().getBytes(StandardCharsets.UTF_8));
            DumpUtil.log("terrain " + suffix + " chunks=" + chunks.size() + " noiseMinY=" + ns.minY() + " noiseHeight=" + ns.height());
        }
    }
}
