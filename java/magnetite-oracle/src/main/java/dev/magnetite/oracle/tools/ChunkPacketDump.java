package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.io.ByteArrayOutputStream;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.EnumMap;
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
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.Tag;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundChunksBiomesPacket;
import net.minecraft.network.protocol.game.ClientboundLevelChunkPacketData;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.biome.BiomeSource;
import net.minecraft.world.level.biome.CachedChunkBiomeResolver;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.LeavesBlock;
import net.minecraft.world.level.block.SlabBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.PalettedContainerRO;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

/** Dumps the chunk data and chunk biome data vanilla sends for terrain chunks, fresh, after a save and load, and with blocks placed on top. */
public final class ChunkPacketDump {
    private ChunkPacketDump() {}

    private static NoiseBasedChunkGenerator generator;
    private static RandomState rs;
    private static NoiseGeneratorSettings settings;
    private static Aquifer.FluidPicker fluidPicker;
    private static BiomeSource biomeSource;
    private static PalettedContainerFactory containers;
    private static RegistryAccess access;
    private static int dimMinY;
    private static int dimHeight;
    private static long seed;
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
            case "nether" -> {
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
            Holder<MultiNoiseBiomeSourceParameterList> preset = access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(dim.equals("nether") ? MultiNoiseBiomeSourceParameterLists.NETHER : MultiNoiseBiomeSourceParameterLists.OVERWORLD);
            biomeSource = MultiNoiseBiomeSource.createFromPreset(preset);
            generator = new NoiseBasedChunkGenerator(biomeSource, settingsHolder);
            Field fluidField = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker");
            fluidField.setAccessible(true);
            fluidPicker = ((Supplier<Aquifer.FluidPicker>) fluidField.get(generator)).get();
            rs = RandomState.createForGenerator(noises, seed, generator, LevelHeightAccessor.create(dimMinY, dimHeight));
            containers = PalettedContainerFactory.create(access);

            List<int[]> chunks = new ArrayList<>();
            if (args.length > 2) {
                for (String part : args[2].split(";")) {
                    String[] t = part.split(",");
                    chunks.add(new int[] {Integer.parseInt(t[0]), Integer.parseInt(t[1])});
                }
            } else {
                chunks = chooseChunks(dim);
            }

            ByteArrayOutputStream out = new ByteArrayOutputStream();
            ByteBuffer head = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN);
            head.putInt(2).putInt(dimMinY).putInt(dimHeight).putInt(chunks.size());
            out.write(head.array());
            for (int[] c : chunks) {
                ProtoChunk chunk = generate(c[0], c[1]);
                LevelChunkSection[] fresh = chunk.getSections();
                LevelChunkSection[] reloaded = reload(fresh);
                ByteBuffer pos = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN);
                pos.putInt(c[0]).putInt(c[1]);
                out.write(pos.array());
                writeBlob(out, chunkData(chunk, fresh));
                writeBlob(out, biomeData(chunk.getPos(), fresh));
                writeBlob(out, chunkData(chunk, reloaded));
                writeBlob(out, biomeData(chunk.getPos(), reloaded));
                List<int[]> placed = decorate(chunk);
                ByteBuffer list = ByteBuffer.allocate(4 + placed.size() * 16).order(ByteOrder.LITTLE_ENDIAN);
                list.putInt(placed.size());
                for (int[] p : placed) {
                    list.putInt(p[0]).putInt(p[1]).putInt(p[2]).putInt(p[3]);
                }
                out.write(list.array());
                writeBlob(out, chunkData(chunk, chunk.getSections()));
                writeBlob(out, chunkData(chunk, reload(chunk.getSections())));
                DumpUtil.log("chunk " + c[0] + " " + c[1] + " biomes " + biomeNames(chunk));
            }
            Path dir = Path.of("oracle", "worldgen");
            Files.createDirectories(dir);
            Path file = dir.resolve("chunk_packet_" + dim + "_" + seed + ".bin");
            Files.write(file, out.toByteArray());
            DumpUtil.log("wrote " + file + " chunks=" + chunks.size() + " bytes=" + out.size());
        }
    }

    private static void writeBlob(ByteArrayOutputStream out, byte[] blob) {
        ByteBuffer len = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN);
        len.putInt(blob.length);
        out.writeBytes(len.array());
        out.writeBytes(blob);
    }

    /** The packet chunk data of the sections, with the client heightmaps of the chunk in id order and no block entities. */
    private static byte[] chunkData(ProtoChunk chunk, LevelChunkSection[] sections) throws Exception {
        // Vanilla collects the heightmaps into a hash map, so the wire order of the three entries is not fixed.
        Map<Heightmap.Types, long[]> heightmaps = new EnumMap<>(Heightmap.Types.class);
        for (Map.Entry<Heightmap.Types, Heightmap> e : chunk.getHeightmaps()) {
            if (e.getKey().sendToClient()) {
                heightmaps.put(e.getKey(), e.getValue().getRawData().clone());
            }
        }
        int size = 0;
        for (LevelChunkSection s : sections) {
            size += s.getSerializedSize();
        }
        FriendlyByteBuf buf = new FriendlyByteBuf(Unpooled.buffer(size));
        for (LevelChunkSection s : sections) {
            s.write(buf);
        }
        if (buf.writerIndex() != size) {
            throw new IllegalStateException("section bytes " + buf.writerIndex() + " expected " + size);
        }
        byte[] buffer = ByteBufUtil.getBytes(buf);
        Constructor<ClientboundLevelChunkPacketData> ctor = ClientboundLevelChunkPacketData.class
            .getDeclaredConstructor(Map.class, byte[].class, List.class);
        ctor.setAccessible(true);
        ClientboundLevelChunkPacketData data = ctor.newInstance(heightmaps, buffer, new ArrayList<>());
        RegistryFriendlyByteBuf out = new RegistryFriendlyByteBuf(Unpooled.buffer(), access);
        ClientboundLevelChunkPacketData.STREAM_CODEC.encode(out, data);
        return ByteBufUtil.getBytes(out);
    }

    /** One chunk entry of the chunks biomes packet, every section biome container in order. */
    private static byte[] biomeData(ChunkPos pos, LevelChunkSection[] sections) {
        FriendlyByteBuf buf = new FriendlyByteBuf(Unpooled.buffer());
        for (LevelChunkSection s : sections) {
            s.getBiomes().write(buf);
        }
        ClientboundChunksBiomesPacket.ChunkBiomeData data = new ClientboundChunksBiomesPacket.ChunkBiomeData(pos, ByteBufUtil.getBytes(buf));
        ByteBuf out = Unpooled.buffer();
        ClientboundChunksBiomesPacket.ChunkBiomeData.STREAM_CODEC.encode(out, data);
        return ByteBufUtil.getBytes(out);
    }

    /** Sections after the chunk save codecs wrote and read them back, like a chunk loaded from disk. */
    private static LevelChunkSection[] reload(LevelChunkSection[] sections) {
        var blockCodec = containers.blockStatesContainerCodec();
        var biomeCodec = containers.biomeContainerCodec();
        LevelChunkSection[] out = new LevelChunkSection[sections.length];
        for (int i = 0; i < sections.length; i++) {
            Tag blocks = blockCodec.encodeStart(NbtOps.INSTANCE, sections[i].getStates()).getOrThrow();
            Tag biomes = biomeCodec.encodeStart(NbtOps.INSTANCE, sections[i].getBiomes()).getOrThrow();
            PalettedContainer<BlockState> states = blockCodec.parse(NbtOps.INSTANCE, blocks).getOrThrow();
            PalettedContainerRO<Holder<Biome>> biomeContainer = biomeCodec.parse(NbtOps.INSTANCE, biomes).getOrThrow();
            out[i] = new LevelChunkSection(states, biomeContainer);
        }
        return out;
    }

    /** One block placed relative to the highest non air block of a column before any placement. */
    private record Step(int x, int z, int dy, BlockState state) {}

    /** Places blocks over the terrain the way features do, so the three client heightmaps part, and lists them. */
    private static List<int[]> decorate(ProtoChunk chunk) {
        // From the features status on every placement updates the final heightmaps like a feature write.
        chunk.setPersistedStatus(ChunkStatus.FEATURES);
        BlockState leaves = Blocks.OAK_LEAVES.defaultBlockState();
        BlockState grass = Blocks.SHORT_GRASS.defaultBlockState();
        List<Step> plan = List.of(
            new Step(1, 1, 1, leaves),
            new Step(2, 3, 1, grass),
            new Step(4, 5, 1, Blocks.SNOW.defaultBlockState()),
            new Step(6, 7, 1, Blocks.OAK_LOG.defaultBlockState()),
            new Step(6, 7, 3, Blocks.GLASS.defaultBlockState()),
            new Step(8, 9, 1, Blocks.WATER.defaultBlockState()),
            new Step(10, 11, 1, Blocks.OAK_SLAB.defaultBlockState().setValue(SlabBlock.WATERLOGGED, true)),
            new Step(12, 13, 1, Blocks.TORCH.defaultBlockState()),
            new Step(14, 15, 1, Blocks.CAVE_AIR.defaultBlockState()),
            new Step(0, 15, 0, Blocks.AIR.defaultBlockState()),
            new Step(15, 0, 1, Blocks.COBWEB.defaultBlockState()),
            new Step(3, 12, 1, leaves),
            new Step(3, 12, 2, grass),
            new Step(13, 8, 1, leaves.setValue(LeavesBlock.WATERLOGGED, true)),
            new Step(5, 6, 1, Blocks.POWDER_SNOW.defaultBlockState()),
            new Step(7, 2, 1, Blocks.LADDER.defaultBlockState()),
            new Step(9, 14, 1, Blocks.SCAFFOLDING.defaultBlockState()),
            new Step(11, 4, Integer.MAX_VALUE, Blocks.STONE.defaultBlockState()));
        int[] tops = new int[256];
        for (int i = 0; i < 256; i++) {
            tops[i] = chunk.getHeight(Heightmap.Types.WORLD_SURFACE, i & 15, i >> 4);
        }
        int minX = chunk.getPos().getMinBlockX();
        int minZ = chunk.getPos().getMinBlockZ();
        List<int[]> out = new ArrayList<>();
        for (Step s : plan) {
            int y = s.dy() == Integer.MAX_VALUE ? chunk.getMaxY() : tops[s.z() * 16 + s.x()] + s.dy();
            chunk.setBlockState(new BlockPos(minX + s.x(), y, minZ + s.z()), s.state(), Block.UPDATE_ALL);
            out.add(new int[] {minX + s.x(), y, minZ + s.z(), Block.BLOCK_STATE_REGISTRY.getId(s.state())});
        }
        return out;
    }

    private static Set<String> biomeNames(ProtoChunk chunk) {
        Set<String> names = new LinkedHashSet<>();
        for (LevelChunkSection s : chunk.getSections()) {
            s.getBiomes().getAll(b -> names.add(b.unwrapKey().get().identifier().getPath()));
        }
        return names;
    }

    private static ProtoChunk biomeChunk(int cx, int cz) {
        return BIOME_CHUNKS.computeIfAbsent(DumpUtil.chunkKey(cx, cz), k -> {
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

    /** Builds a chunk through the biomes and terrain statuses with carvers and no structures. */
    private static ProtoChunk generate(int cx, int cz) throws Exception {
        LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
        ProtoChunk chunk = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, accessor, containers, null);
        NoiseSettings ns = settings.noiseSettings().clampToHeightAccessor(accessor);
        DensityVolume volume = new DensityVolume(16, ns.height(), 16, cx * 16, ns.minY(), cz * 16);
        for (int dx = -1; dx <= 1; dx++) {
            for (int dz = -1; dz <= 1; dz++) {
                biomeChunk(cx + dx, cz + dz);
            }
        }
        chunk.fillBiomes(new CachedChunkBiomeResolver(chunk, stored(), BiomeManager.obfuscateSeed(seed)));
        chunk.setPersistedStatus(ChunkStatus.BIOMES);
        try (NoiseChunk nc = DumpUtil.noiseChunk(settings, rs, fluidPicker, volume, Beardifier.EMPTY)) {
            DumpUtil.buildTerrain(generator, settings, rs, chunk, nc, true);
        }
        return chunk;
    }

    /** The origin chunk plus the nearest chunk that mixes each target biome with another one. */
    private static List<int[]> chooseChunks(String dim) {
        String[] targets;
        int y;
        if (dim.equals("nether")) {
            targets = new String[] {"soul_sand_valley", "basalt_deltas"};
            y = 64;
        } else {
            targets = new String[] {"river", "beach", "ocean", "frozen_ocean", "stony_shore", "snowy_slopes"};
            y = 62;
        }
        NoiseBiomeResolver resolver = biomeSource.createUncachedResolver(rs);
        List<int[]> out = new ArrayList<>();
        out.add(new int[] {0, 0});
        Set<Long> taken = new LinkedHashSet<>();
        taken.add(DumpUtil.chunkKey(0, 0));
        Set<String> left = new LinkedHashSet<>();
        for (String t : targets) {
            left.add("minecraft:" + t);
        }
        int qy = QuartPos.fromBlock(y);
        for (int r = 1; r <= 96 && !left.isEmpty(); r++) {
            for (int dx = -r; dx <= r && !left.isEmpty(); dx++) {
                for (int dz = -r; dz <= r && !left.isEmpty(); dz++) {
                    if (Math.max(Math.abs(dx), Math.abs(dz)) != r || taken.contains(DumpUtil.chunkKey(dx, dz))) {
                        continue;
                    }
                    Set<String> names = new LinkedHashSet<>();
                    for (int qx = 0; qx < 4; qx++) {
                        for (int qz = 0; qz < 4; qz++) {
                            names.add(resolver.getNoiseBiome(dx * 4 + qx, qy, dz * 4 + qz).unwrapKey().get().identifier().toString());
                        }
                    }
                    if (names.size() < 2) {
                        continue;
                    }
                    for (String t : List.copyOf(left)) {
                        if (names.contains(t)) {
                            left.remove(t);
                            if (taken.add(DumpUtil.chunkKey(dx, dz))) {
                                out.add(new int[] {dx, dz});
                                DumpUtil.log("target " + t + " at " + dx + "," + dz + " with " + names);
                            }
                        }
                    }
                }
            }
        }
        for (String t : left) {
            DumpUtil.log("target " + t + " not found");
        }
        return out;
    }
}
