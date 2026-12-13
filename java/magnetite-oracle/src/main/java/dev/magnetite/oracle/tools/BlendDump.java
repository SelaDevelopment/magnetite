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
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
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
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.NoiseBiomeChunk;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.VerticalAnchor;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.blending.BlendingData;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

/** Generates new overworld chunks beside chunks of another seed that keep blending data, like terrain next to an old world. */
public final class BlendDump {
    private BlendDump() {}

    static final int MIN_Y = -64;
    static final int HEIGHT = 384;

    /** Old chunks lie west of x 0 and north of z minus 1 inside the window the test reads. */
    static boolean isOld(int x, int z) {
        return x <= -1 || z <= -2;
    }

    /** A generation region that answers from the chunks this tool keeps, built without its constructor. */
    static final class Region extends WorldGenRegion {
        ChunkPos centerPos;
        BlendDump.World world;

        private Region() {
            super(null, null, null, null);
        }

        @Override
        public ChunkPos getCenter() {
            return this.centerPos;
        }

        @Override
        public boolean isOldChunkAround(final ChunkPos pos, final int range) {
            for (int x = pos.x() - range; x <= pos.x() + range; x++) {
                for (int z = pos.z() - range; z <= pos.z() + range; z++) {
                    if (isOld(x, z)) {
                        return true;
                    }
                }
            }
            return false;
        }

        @Override
        public ChunkAccess getChunk(final int chunkX, final int chunkZ) {
            return this.world.chunk(chunkX, chunkZ);
        }

        @Override
        public ChunkAccess getChunk(final int chunkX, final int chunkZ, final ChunkStatus status, final boolean load) {
            return this.world.chunk(chunkX, chunkZ);
        }
    }

    /** Every chunk the tool made, old chunks complete and new chunks as far as they were asked for. */
    static final class World {
        final Map<Long, ProtoChunk> chunks = new HashMap<>();
        final Set<Long> noiseDone = new HashSet<>();
        NoiseBasedChunkGenerator generator;
        NoiseGeneratorSettings settings;
        Aquifer.FluidPicker fluidPicker;
        PalettedContainerFactory factory;
        LevelHeightAccessor accessor;
        RandomState fresh;
        RandomState old;
        boolean keepNoise;

        Region region(int x, int z) {
            Region r = DumpUtil.alloc(Region.class);
            r.centerPos = new ChunkPos(x, z);
            r.world = this;
            return r;
        }

        ProtoChunk chunk(int x, int z) {
            long key = DumpUtil.chunkKey(x, z);
            ProtoChunk c = this.chunks.get(key);
            if (c == null) {
                c = isOld(x, z) ? this.oldChunk(x, z) : new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, this.accessor, this.factory, null);
                this.chunks.put(key, c);
            }
            return c;
        }

        /** A complete chunk of the old seed that keeps blending data over the whole 26.3 height. */
        ProtoChunk oldChunk(int x, int z) {
            BlendingData data = BlendingData.unpack(new BlendingData.Packed(MIN_Y >> 4, (MIN_Y + HEIGHT) >> 4, Optional.empty()));
            ProtoChunk c = new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, this.accessor, this.factory, data);
            this.generator.createNoiseBiomes(this.old, Blender.empty(), c, this.factory).join();
            c.setPersistedStatus(ChunkStatus.NOISE_BIOMES);
            Climate.Sampler sampler = this.old.createClimateSampler(SamplerContext.builder().enableCaches().build());
            NoiseBiomeResolver unblended = this.generator.getBiomeSource().createResolver(sampler);
            this.generator.createBiomes(unblended, this.old, c).join();
            c.setPersistedStatus(ChunkStatus.BIOMES);
            try {
                this.terrain(c, this.old, Blender.empty(), null);
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
            // Chunks of 26.3 worlds wait at the noise biomes status with their old biomes until they are upgraded.
            if (!this.keepNoise) {
                c.setNoiseBiomeChunk(null);
            }
            c.setPersistedStatus(ChunkStatus.FULL);
            return c;
        }

        /** The noise biomes step of a new chunk, blended into the old chunks around it. */
        ProtoChunk noiseBiomes(int x, int z) {
            ProtoChunk c = this.chunk(x, z);
            if (!isOld(x, z) && this.noiseDone.add(DumpUtil.chunkKey(x, z))) {
                this.generator.createNoiseBiomes(this.fresh, Blender.of(this.region(x, z)), c, this.factory).join();
                c.setPersistedStatus(ChunkStatus.NOISE_BIOMES);
            }
            return c;
        }

        /** The biomes step, which reads the noise biomes of the chunk and its neighbours or the block biomes of finished ones. */
        void biomes(int x, int z) {
            Map<Long, NoiseBiomeResolver> near = new HashMap<>();
            for (int dx = -1; dx <= 1; dx++) {
                for (int dz = -1; dz <= 1; dz++) {
                    ProtoChunk n = this.noiseBiomes(x + dx, z + dz);
                    NoiseBiomeChunk nb = n.getNoiseBiomeChunk();
                    NoiseBiomeResolver r = nb != null ? nb
                        : (qx, qy, qz) -> n.getBiome(QuartPos.toBlock(qx), QuartPos.toBlock(qy), QuartPos.toBlock(qz));
                    near.put(DumpUtil.chunkKey(x + dx, z + dz), r);
                }
            }
            ProtoChunk c = this.chunk(x, z);
            NoiseBiomeResolver resolver = (qx, qy, qz) -> near.get(DumpUtil.chunkKey(QuartPos.toSection(qx), QuartPos.toSection(qz)))
                .getNoiseBiome(qx, qy, qz);
            this.generator.createBiomes(resolver, this.fresh, c).join();
            c.setPersistedStatus(ChunkStatus.BIOMES);
        }

        /** The terrain step like the vanilla generator, with blending fields and the carver filter. */
        void terrain(ProtoChunk chunk, RandomState rs, Blender blender, WorldGenRegion carverRegion) throws ReflectiveOperationException {
            ChunkPos pos = chunk.getPos();
            DensityVolume volume = new DensityVolume(16, HEIGHT, 16, pos.getMinBlockX(), MIN_Y, pos.getMinBlockZ());
            ContextMap.Builder fields = ContextMap.builder().set(Beardifier.CONTEXT_KEY, Beardifier.EMPTY);
            if (!blender.isEmpty()) {
                Blender.OutputBuffer buffer = blender.blendOffsetAndFactor(volume);
                fields.set(Blender.CONTEXT_KEY, blender)
                    .set(Blender.ALPHA_KEY, buffer.createAlphaSampler())
                    .set(Blender.OFFSET_KEY, buffer.createOffsetSampler());
            }
            try (NoiseChunk nc = new NoiseChunk(rs, volume, fields.build(), this.settings.noiseRouter().finalDensity(),
                    this.settings.aquifers().orElse(null), this.fluidPicker)) {
                Climate.Sampler climate = this.settings.noiseRouter().createClimateSampler(nc.cachingSamplers());
                NoiseBiomeResolver carverBiomes = this.generator.getBiomeSource().createResolver(climate);
                Method carve = NoiseBasedChunkGenerator.class.getDeclaredMethod("generateCarvingMask", ChunkAccess.class, Blender.class,
                    RandomState.class, WorldGenRegion.class, NoiseBiomeResolver.class, LevelHeightAccessor.class, VerticalAnchor.Context.class);
                carve.setAccessible(true);
                CarvingMask mask = (CarvingMask) carve.invoke(this.generator, chunk, blender, rs, carverRegion, carverBiomes,
                    chunk.getHeightAccessorForGeneration(), rs.verticalAnchors());
                new ChunkTerrainBuilder(rs, nc.cachingSamplers(), nc.volumeWithBlocks(), this.settings.materialRule().value(), chunk, null)
                    .fillChunk(chunk, nc, mask);
            }
            Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
            Heightmap.copyHeightmap(chunk, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
            Heightmap.copyHeightmap(chunk, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
        }
    }

    /** Entry point, the new seed, the old seed and noise when old chunks keep their noise biomes. */
    @SuppressWarnings("unchecked")
    public static void run(String[] args) throws Exception {
        long seed = Long.parseLong(args[0]);
        long oldSeed = Long.parseLong(args[1]);
        boolean keepNoise = args.length > 2 && args[2].equals("noise");
        String name = "blend_" + seed + "_" + oldSeed + (keepNoise ? "_noise" : "");
        Path dir = Path.of("oracle", "worldgen");
        Files.createDirectories(dir);
        List<int[]> targets = new ArrayList<>();
        for (int z = -1; z <= 2; z++) {
            for (int x = 0; x <= 3; x++) {
                targets.add(new int[] {x, z});
            }
        }
        try (VanillaContext ctx = VanillaContext.load()) {
            RegistryAccess access = ctx.registries().compositeAccess();
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            Holder<NoiseGeneratorSettings> settingsHolder = access.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace("overworld")));
            Holder<MultiNoiseBiomeSourceParameterList> preset = access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
            NoiseBasedChunkGenerator generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), settingsHolder);
            Field fluidField = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker");
            fluidField.setAccessible(true);

            World world = new World();
            world.generator = generator;
            world.keepNoise = keepNoise;
            world.settings = settingsHolder.value();
            world.fluidPicker = ((Supplier<Aquifer.FluidPicker>) fluidField.get(generator)).get();
            world.factory = PalettedContainerFactory.create(access);
            world.accessor = LevelHeightAccessor.create(MIN_Y, HEIGHT);
            world.fresh = RandomState.createForGenerator(noises, seed, generator, world.accessor);
            world.old = RandomState.createForGenerator(noises, oldSeed, generator, world.accessor);

            Map<String, Integer> names = new LinkedHashMap<>();
            ByteArrayOutputStream bin = new ByteArrayOutputStream();
            for (int[] t : targets) {
                int x = t[0];
                int z = t[1];
                ProtoChunk chunk = world.noiseBiomes(x, z);
                short[] noise = new short[HEIGHT / 4 * 16];
                for (int qy = 0; qy < HEIGHT / 4; qy++) {
                    for (int qz = 0; qz < 4; qz++) {
                        for (int qx = 0; qx < 4; qx++) {
                            Holder<Biome> b = chunk.getNoiseBiomeChunk().getNoiseBiome(qx, (MIN_Y >> 2) + qy, qz);
                            noise[(qy * 4 + qz) * 4 + qx] = index(names, b);
                        }
                    }
                }
                world.biomes(x, z);
                world.terrain(chunk, world.fresh, Blender.of(world.region(x, z)), world.region(x, z));
                ByteBuffer rec = ByteBuffer.allocate(8 + (noise.length + HEIGHT * 256 * 2) * 2).order(ByteOrder.LITTLE_ENDIAN);
                rec.putInt(x).putInt(z);
                for (short s : noise) {
                    rec.putShort(s);
                }
                for (int y = 0; y < HEIGHT; y++) {
                    for (int lz = 0; lz < 16; lz++) {
                        for (int lx = 0; lx < 16; lx++) {
                            int id = Block.BLOCK_STATE_REGISTRY.getId(chunk.getBlockState(new BlockPos(lx, MIN_Y + y, lz)));
                            rec.putShort((short) id);
                        }
                    }
                }
                for (int y = 0; y < HEIGHT; y++) {
                    for (int lz = 0; lz < 16; lz++) {
                        for (int lx = 0; lx < 16; lx++) {
                            rec.putShort(index(names, chunk.getBiome(lx, MIN_Y + y, lz)));
                        }
                    }
                }
                bin.write(rec.array());
                DumpUtil.log("[blend] chunk " + x + " " + z);
            }
            Files.write(dir.resolve(name + ".bin"), bin.toByteArray());
            Files.write(dir.resolve(name + "_names.txt"), String.join("\n", names.keySet()).getBytes());
        }
    }

    private static short index(Map<String, Integer> names, Holder<Biome> b) {
        String name = b.unwrapKey().orElseThrow().identifier().toString();
        Integer i = names.get(name);
        if (i == null) {
            i = names.size();
            names.put(name, i);
        }
        return (short) (int) i;
    }
}
