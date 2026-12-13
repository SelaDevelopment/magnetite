package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.function.Supplier;
import java.util.stream.Stream;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.SectionPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.LongArrayTag;
import net.minecraft.nbt.NbtUtils;
import net.minecraft.nbt.Tag;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ChunkGenerationTask;
import net.minecraft.server.level.ChunkLevel;
import net.minecraft.server.level.ChunkMap;
import net.minecraft.server.level.FullChunkStatus;
import net.minecraft.server.level.GeneratingChunkMap;
import net.minecraft.server.level.GenerationChunkHolder;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ThreadedLevelLightEngine;
import net.minecraft.util.SimpleBitStorage;
import net.minecraft.util.StaticCache2D;
import net.minecraft.util.datafix.DataFixTypes;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.Difficulty;
import net.minecraft.world.entity.ai.village.poi.PoiManager;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.DataLayer;
import net.minecraft.world.level.chunk.ImposterProtoChunk;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.LightChunkGetter;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.chunk.status.ChunkStep;
import net.minecraft.world.level.chunk.status.WorldGenContext;
import net.minecraft.world.level.chunk.storage.RegionStorageInfo;
import net.minecraft.world.level.chunk.storage.SerializableChunkData;
import net.minecraft.world.level.chunk.storage.SimpleRegionStorage;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.synth.NormalNoise;
import net.minecraft.world.level.storage.ServerLevelData;

/** Upgrades region files of older versions with the vanilla fixers and generation tasks, and keeps the saves before and after. */
public final class RetroDump {
    private RetroDump() {}

    /** Data version of 1.17.1, the last one before the build height grew. */
    private static final int BEFORE_HEIGHT = 2730;
    /** Data version of 1.18.2, the form the tall chunks are handed over in. */
    private static final int AFTER_HEIGHT = 2975;
    /** Data version of 26.3, the last one whose full chunks rebuild their biomes. */
    private static final int BEFORE_NOISE_BIOMES = 5023;

    /** Blocks an untouched chunk of the older version may hold, everything else turns to stone. */
    private static Set<Block> oldBlocks;

    private static NoiseBasedChunkGenerator generator;
    private static RegistryAccess access;
    private static ServerLevel level;
    private static SavedMap chunkMap;
    private static WorldGenContext context;
    private static BlendDump.World old;

    /** The chunk map the level answers from, which only knows the random state and the region files. */
    static final class SavedMap extends ChunkMap {
        private RandomState random;
        private ChunkGeneratorStructureState structures;
        private SimpleRegionStorage disk;

        private SavedMap() {
            super(null, null, null, null, null, null, null, null, null, null, 0, false);
        }

        @Override
        protected RandomState randomState() {
            return this.random;
        }

        @Override
        protected ChunkGeneratorStructureState generatorState() {
            return this.structures;
        }

        @Override
        public boolean isOldChunkAround(final ChunkPos pos, final int range) {
            return this.disk.isOldChunkAround(pos, range);
        }
    }

    /** Points of interest do not matter here. */
    static final class NoPoi extends PoiManager {
        private NoPoi() {
            super(null, null, null, false, null, null);
        }

        @Override
        public void checkConsistencyWithBlocks(final SectionPos sectionPos, final LevelChunkSection blockSection) {}
    }

    /** A light engine that takes no work, since only blocks and biomes are compared. */
    static final class Dark extends ThreadedLevelLightEngine {
        private Dark(final LightChunkGetter chunks) {
            super(chunks, null, true, null, null);
        }

        @Override
        public void checkBlock(final BlockPos pos) {}

        @Override
        public void updateSectionStatus(final SectionPos pos, final boolean empty) {}

        @Override
        public void retainData(final ChunkPos pos, final boolean retain) {}

        @Override
        public void queueSectionData(final LightLayer layer, final SectionPos pos, final DataLayer data) {}
    }

    /** A holder that may reach every status. */
    static final class Slot extends GenerationChunkHolder {
        Slot(final ChunkPos pos) {
            super(pos);
            this.updateHighestAllowedStatus(null);
        }

        @Override
        protected void addSaveDependency(final CompletableFuture<?> sync) {}

        @Override
        public int getTicketLevel() {
            return ChunkLevel.byStatus(FullChunkStatus.FULL);
        }

        @Override
        public int getQueueLevel() {
            return this.getTicketLevel();
        }
    }

    /** One server run over a folder of region files, driven by the vanilla generation tasks. */
    static final class Session implements GeneratingChunkMap {
        private final SimpleRegionStorage disk;
        private final Map<Long, Slot> slots = new HashMap<>();
        private final NoPoi poi = DumpUtil.alloc(NoPoi.class);

        Session(final SimpleRegionStorage disk) {
            this.disk = disk;
            chunkMap.disk = disk;
        }

        /** Brings a chunk to a status, with everything it needs around it. */
        void run(final ChunkStatus target, final ChunkPos pos) {
            ChunkGenerationTask task = ChunkGenerationTask.create(this, target, pos);
            while (true) {
                CompletableFuture<?> wait = task.runUntilWait();
                if (wait == null) {
                    return;
                }
                wait.join();
            }
        }

        ChunkAccess latest(final int x, final int z) {
            return this.slots.get(ChunkPos.pack(x, z)).getLatestChunk();
        }

        private ChunkAccess load(final ChunkPos pos) {
            Optional<CompoundTag> saved = this.disk.read(pos).join();
            if (saved.isEmpty()) {
                return new ProtoChunk(pos, UpgradeData.EMPTY, level, level.palettedContainerFactory(), null);
            }
            CompoundTag tag = upgrade(this.disk, saved.get(), SharedConstants.getCurrentVersion().dataVersion().version());
            return SerializableChunkData.parse(level, level.palettedContainerFactory(), tag).read(level, this.poi, this.disk.storageInfo(), pos);
        }

        @Override
        public GenerationChunkHolder acquireGeneration(final long node) {
            Slot slot = this.slots.computeIfAbsent(node, n -> new Slot(ChunkPos.unpack(n)));
            slot.increaseGenerationRefCount();
            return slot;
        }

        @Override
        public void releaseGeneration(final GenerationChunkHolder holder) {
            holder.decreaseGenerationRefCount();
        }

        @Override
        public CompletableFuture<ChunkAccess> applyStep(final GenerationChunkHolder holder, final ChunkStep step,
                final StaticCache2D<GenerationChunkHolder> cache) {
            CompletableFuture<ChunkAccess> done;
            try {
                done = step.targetStatus() == ChunkStatus.EMPTY
                    ? CompletableFuture.completedFuture(this.load(holder.getPos()))
                    : step.apply(context, cache, holder.getChunkIfPresentUnchecked(step.targetStatus().getParent()));
            } catch (Throwable t) {
                done = CompletableFuture.failedFuture(t);
            }
            // A failed step would leave the task waiting forever, so the tool ends here.
            return done.whenComplete((chunk, error) -> {
                if (error != null) {
                    DumpUtil.log("step " + step.targetStatus() + " of " + holder.getPos() + " failed");
                    error.printStackTrace();
                    Runtime.getRuntime().halt(1);
                }
            });
        }

        @Override
        public ChunkGenerationTask scheduleGenerationTask(final ChunkStatus target, final ChunkPos pos) {
            return ChunkGenerationTask.create(this, target, pos);
        }

        @Override
        public void runGenerationTasks() {}
    }

    private static CompoundTag upgrade(final SimpleRegionStorage disk, final CompoundTag tag, final int version) {
        return disk.upgradeChunkTag(tag, -1, ChunkMap.getChunkDataFixContextTag(Level.OVERWORLD, generator.getTypeNameForDataFixer()), version);
    }

    private static SimpleRegionStorage storage(final Path dir) throws IOException {
        Path region = dir.resolve("region");
        if (Files.exists(region)) {
            try (Stream<Path> files = Files.walk(region)) {
                for (Path p : files.sorted(Comparator.reverseOrder()).toList()) {
                    Files.delete(p);
                }
            }
        }
        Files.createDirectories(region);
        return new SimpleRegionStorage(new RegionStorageInfo("oracle", Level.OVERWORLD, "chunk"), region, DataFixers.getDataFixer(), false,
            DataFixTypes.CHUNK);
    }

    private static CompoundTag save(final ChunkAccess chunk) {
        return SerializableChunkData.copyOf(level, chunk).write();
    }

    /** A full chunk as 26.3 saved it, with its biomes per section and no blending data. */
    private static CompoundTag chunkBeforeNoiseBiomes(final int x, final int z) {
        CompoundTag tag = save(old.oldChunk(x, z));
        for (Tag entry : tag.getListOrEmpty("sections")) {
            CompoundTag section = (CompoundTag) entry;
            section.put("biomes", section.remove("noise_biomes"));
        }
        tag.remove("status");
        tag.putString("Status", "minecraft:full");
        tag.remove("blending_data");
        tag.putInt("DataVersion", BEFORE_NOISE_BIOMES);
        return tag;
    }

    /** A block state under the field names it had before they became lower case. */
    private static CompoundTag oldState(final BlockState state) {
        CompoundTag tag = NbtUtils.writeBlockState(state);
        tag.put("Name", tag.remove("id"));
        Tag properties = tag.remove("properties");
        if (properties != null) {
            tag.put("Properties", properties);
        }
        return tag;
    }

    /** A full chunk as 1.17 saved it, sixteen sections above a floor of bedrock with a hole, a chest and maybe a mineshaft start. */
    private static CompoundTag chunkBeforeHeight(final int x, final int z, final CompoundTag structures) {
        ProtoChunk chunk = old.oldChunk(x, z);
        BlockPos.MutableBlockPos at = new BlockPos.MutableBlockPos();
        ListTag sections = new ListTag();
        for (int s = 0; s < 16; s++) {
            Map<BlockState, Integer> palette = new LinkedHashMap<>();
            int[] cells = new int[4096];
            for (int i = 0; i < 4096; i++) {
                int lx = i & 15;
                int lz = i >> 4 & 15;
                int y = s * 16 + (i >> 8);
                BlockState state = chunk.getBlockState(at.set(x * 16 + lx, y, z * 16 + lz));
                if (!oldBlocks.contains(state.getBlock())) {
                    state = Blocks.STONE.defaultBlockState();
                }
                if (y <= 4 && (lx * 7 + lz * 13 + y * 5) % 5 >= y) {
                    state = Blocks.BEDROCK.defaultBlockState();
                }
                if (y <= 8 && lx >= 4 && lx <= 6 && lz >= 7 && lz <= 10) {
                    state = Blocks.AIR.defaultBlockState();
                }
                if (y == 40 && lx == 8 && lz == 8) {
                    state = Blocks.CHEST.defaultBlockState();
                }
                Integer id = palette.get(state);
                if (id == null) {
                    id = palette.size();
                    palette.put(state, id);
                }
                cells[i] = id;
            }
            if (palette.size() == 1 && palette.containsKey(Blocks.AIR.defaultBlockState())) {
                continue;
            }
            int bits = Math.max(4, 32 - Integer.numberOfLeadingZeros(palette.size() - 1));
            SimpleBitStorage data = new SimpleBitStorage(bits, 4096);
            for (int i = 0; i < 4096; i++) {
                data.set(i, cells[i]);
            }
            ListTag names = new ListTag();
            palette.keySet().forEach(state -> names.add(oldState(state)));
            CompoundTag section = new CompoundTag();
            section.putByte("Y", (byte) s);
            section.put("Palette", names);
            section.putLongArray("BlockStates", data.getRaw());
            sections.add(section);
        }
        // Numbers of plains, forest, taiga, savanna and jungle in that version.
        int[] ids = {1, 4, 5, 35, 21};
        int[] biomes = new int[1024];
        for (int i = 0; i < biomes.length; i++) {
            biomes[i] = ids[Math.floorMod((x * 4 + (i & 3) >> 3) + (z * 4 + (i >> 2 & 3) >> 3) * 2 + (i >> 8), ids.length)];
        }
        CompoundTag chest = new CompoundTag();
        chest.putString("id", "minecraft:chest");
        chest.putInt("x", x * 16 + 8);
        chest.putInt("y", 40);
        chest.putInt("z", z * 16 + 8);
        ListTag blockEntities = new ListTag();
        blockEntities.add(chest);
        CompoundTag body = new CompoundTag();
        body.putInt("xPos", x);
        body.putInt("zPos", z);
        body.putString("Status", "full");
        body.putLong("LastUpdate", 0L);
        body.putLong("InhabitedTime", 1200L);
        body.putIntArray("Biomes", biomes);
        body.put("Sections", sections);
        body.put("TileEntities", blockEntities);
        body.put("Structures", structures);
        CompoundTag tag = new CompoundTag();
        tag.putInt("DataVersion", BEFORE_HEIGHT);
        tag.put("Level", body);
        return tag;
    }

    private static StructureStart start(final Holder<Structure> structure, final RandomState rs, final long seed, final ChunkPos pos,
            final boolean anyBiome) {
        var climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
        return structure.value().generate(structure, Level.OVERWORLD, access, generator, generator.getBiomeSource(), climate, rs,
            level.getServer().getStructureTemplateManager(), seed, pos, level, anyBiome ? biome -> true : structure.value().biomes()::contains);
    }

    /** The nearest chunk that starts a structure wholly below zero, which an upgrading chunk keeps. */
    private static ChunkPos buriedStart(final String name, final long seed) {
        Holder<StructureSet> set = access.lookupOrThrow(Registries.STRUCTURE_SET)
            .getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET, Identifier.withDefaultNamespace(name)));
        for (int r = 0; r < 400; r++) {
            for (int x = -r; x <= r; x++) {
                for (int z = -r; z <= r; z++) {
                    if (Math.max(Math.abs(x), Math.abs(z)) != r || !set.value().placement().isStructureChunk(chunkMap.structures, x, z)) {
                        continue;
                    }
                    ChunkPos pos = new ChunkPos(x, z);
                    StructureStart start = start(set.value().structures().getFirst().structure(), chunkMap.random, seed, pos, false);
                    if (start != null && start.getBoundingBox().minY() >= -64 && start.getBoundingBox().maxY() < 0) {
                        DumpUtil.log(name + " at " + pos + " " + start.getBoundingBox());
                        return pos;
                    }
                }
            }
        }
        throw new IllegalStateException("no " + name);
    }

    private static Object levelData() {
        return Proxy.newProxyInstance(RetroDump.class.getClassLoader(), new Class<?>[] {ServerLevelData.class},
            (proxy, method, args) -> {
                Class<?> type = method.getReturnType();
                if (type == Difficulty.class) {
                    return Difficulty.NORMAL;
                } else if (type == long.class) {
                    return 0L;
                } else if (type == int.class) {
                    return 0;
                } else if (type == float.class) {
                    return 0f;
                } else if (type == boolean.class) {
                    return false;
                }
                return null;
            });
    }

    /** Entry point, the seed of the world and the seed its old chunks were made with. */
    @SuppressWarnings("unchecked")
    public static void run(final String[] args) throws Exception {
        long seed = Long.parseLong(args[0]);
        long oldSeed = Long.parseLong(args[1]);
        try (VanillaContext ctx = VanillaContext.load()) {
            access = ctx.registries().compositeAccess();
            oldBlocks = Set.of(Blocks.AIR, Blocks.STONE, Blocks.WATER, Blocks.LAVA, Blocks.GRASS_BLOCK, Blocks.DIRT,
                Blocks.COARSE_DIRT, Blocks.PODZOL, Blocks.SAND, Blocks.SANDSTONE, Blocks.RED_SAND, Blocks.GRAVEL, Blocks.SNOW_BLOCK, Blocks.ICE,
                Blocks.PACKED_ICE, Blocks.TERRACOTTA);
            Holder<NoiseGeneratorSettings> settings = access.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace("overworld")));
            generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(
                access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD)),
                settings);
            Holder<DimensionType> dimension = access.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
            DumpUtil.LevelStub stub = DumpUtil.serverLevel(ctx, access, dimension, generator, seed, "retrodump");
            level = stub.level();
            LevelHeightAccessor accessor = LevelHeightAccessor.create(BlendDump.MIN_Y, BlendDump.HEIGHT);
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            prepareLevel(ctx, stub, RandomState.createForGenerator(noises, seed, generator, accessor), seed);

            old = new BlendDump.World();
            old.generator = generator;
            old.keepNoise = true;
            old.settings = settings.value();
            Field fluids = NoiseBasedChunkGenerator.class.getDeclaredField("globalFluidPicker");
            fluids.setAccessible(true);
            old.fluidPicker = ((Supplier<Aquifer.FluidPicker>) fluids.get(generator)).get();
            old.factory = PalettedContainerFactory.create(access);
            old.accessor = accessor;
            old.old = RandomState.createForGenerator(noises, oldSeed, generator, accessor);

            ChunkPos buried = buriedStart("trial_chambers", seed);
            dump(new ChunkPos(buried.x() + 3, buried.z() - 3), seed, oldSeed);
        }
        // The worker threads of the region files would keep the process alive.
        System.exit(0);
    }

    /** Fills in what loading, saving and the generation steps read from the level and its server. */
    private static void prepareLevel(final VanillaContext ctx, final DumpUtil.LevelStub stub, final RandomState random, final long seed)
            throws Exception {
        DumpUtil.set(level.getServer(), "registries", ctx.registries());
        DumpUtil.set(level, "dimension", Level.OVERWORLD);
        DumpUtil.set(level, "palettedContainerFactory", PalettedContainerFactory.create(access));
        DumpUtil.set(level, "structureManager", new StructureManager(level, new WorldOptions(seed, true, false), null));
        Object data = levelData();
        DumpUtil.set(level, "levelData", data);
        DumpUtil.set(level, "serverLevelData", data);
        context = new WorldGenContext(level, generator, stub.templates(), null, null, null);
        chunkMap = DumpUtil.alloc(SavedMap.class);
        chunkMap.random = random;
        chunkMap.structures = generator.createState(access.lookupOrThrow(Registries.STRUCTURE_SET), random, seed);
        DumpUtil.set(chunkMap, "worldGenContext", context);
        DumpUtil.set(chunkMap, "entityMap", new Int2ObjectOpenHashMap<>());
        DumpUtil.set(level.getChunkSource(), "chunkMap", chunkMap);
        LightChunkGetter chunks = (LightChunkGetter) Proxy.newProxyInstance(RetroDump.class.getClassLoader(),
            new Class<?>[] {LightChunkGetter.class}, (proxy, method, args) -> method.getName().equals("getLevel") ? level : null);
        DumpUtil.set(level.getChunkSource(), "lightEngine", new Dark(chunks));
    }

    /** Chunks of 1.17 lie southwest of the middle, full chunks of 26.3 northwest, and the east is not generated yet. */
    private static void dump(final ChunkPos middle, final long seed, final long oldSeed) throws Exception {
        Path root = Path.of("oracle", "worldgen", "retro_" + seed + "_" + oldSeed);
        Map<ChunkPos, CompoundTag> saved = new LinkedHashMap<>();
        Holder<Structure> mineshaft = access.lookupOrThrow(Registries.STRUCTURE)
            .getOrThrow(ResourceKey.create(Registries.STRUCTURE, Identifier.withDefaultNamespace("mineshaft")));
        StructureStart oldStart = start(mineshaft, old.old, oldSeed, middle, true);
        DumpUtil.log("mineshaft at " + middle + " " + oldStart.getBoundingBox());
        try (SimpleRegionStorage fixer = storage(root.resolve("work"))) {
            for (int dx = -13; dx <= 0; dx++) {
                for (int dz = -12; dz <= 13; dz++) {
                    ChunkPos pos = new ChunkPos(middle.x() + dx, middle.z() + dz);
                    if (dz < 0) {
                        saved.put(pos, chunkBeforeNoiseBiomes(pos.x(), pos.z()));
                        continue;
                    }
                    CompoundTag starts = new CompoundTag();
                    CompoundTag references = new CompoundTag();
                    if (pos.equals(middle)) {
                        CompoundTag tag = oldStart.createTag(StructurePieceSerializationContext.fromLevel(level), pos);
                        tag.putString("id", "mineshaft");
                        starts.put("mineshaft", tag);
                    }
                    if (oldStart.getBoundingBox().intersects(pos.getMinBlockX(), pos.getMinBlockZ(), pos.getMaxBlockX(), pos.getMaxBlockZ())) {
                        references.put("mineshaft", new LongArrayTag(new long[] {middle.pack()}));
                    }
                    CompoundTag structures = new CompoundTag();
                    structures.put("Starts", starts);
                    structures.put("References", references);
                    saved.put(pos, upgrade(fixer, chunkBeforeHeight(pos.x(), pos.z(), structures), AFTER_HEIGHT));
                }
            }
        }
        DumpUtil.log("made " + saved.size() + " old chunks");

        Map<String, ChunkPos> cases = new LinkedHashMap<>();
        cases.put("tall_edge", middle);
        cases.put("tall_inside", new ChunkPos(middle.x() - 3, middle.z() + 3));
        cases.put("fresh_edge", new ChunkPos(middle.x() + 1, middle.z()));
        cases.put("biomes_only", new ChunkPos(middle.x() - 1, middle.z() - 2));
        Set<ChunkPos> window = new HashSet<>();
        List<ChunkPos> order = new ArrayList<>();
        for (ChunkPos center : cases.values()) {
            for (int dx = -3; dx <= 3; dx++) {
                for (int dz = -3; dz <= 3; dz++) {
                    ChunkPos pos = new ChunkPos(center.x() + dx, center.z() + dz);
                    if (window.add(pos)) {
                        order.add(pos);
                    }
                }
            }
        }
        Map<ChunkPos, CompoundTag> decorated = new LinkedHashMap<>();
        try (SimpleRegionStorage disk = storage(root.resolve("work"))) {
            store(disk, saved);
            Session session = new Session(disk);
            for (ChunkPos pos : order) {
                session.run(ChunkStatus.FEATURES, pos);
            }
            for (ChunkPos pos : order) {
                decorated.put(pos, save(session.latest(pos.x(), pos.z())));
            }
        }
        DumpUtil.log("decorated " + decorated.size() + " chunks");

        StringBuilder list = new StringBuilder();
        for (Map.Entry<String, ChunkPos> entry : cases.entrySet()) {
            ChunkPos center = entry.getValue();
            Map<ChunkPos, CompoundTag> before = new LinkedHashMap<>(saved);
            before.putAll(decorated);
            before.remove(center);
            if (saved.containsKey(center)) {
                before.put(center, saved.get(center));
            }
            Path dir = root.resolve(entry.getKey());
            Map<ChunkPos, CompoundTag> after = new LinkedHashMap<>();
            try (SimpleRegionStorage disk = storage(dir)) {
                store(disk, before);
                Session session = new Session(disk);
                session.run(ChunkStatus.FEATURES, center);
                for (int dx = -1; dx <= 1; dx++) {
                    for (int dz = -1; dz <= 1; dz++) {
                        ChunkAccess chunk = session.latest(center.x() + dx, center.z() + dz);
                        after.put(chunk.getPos(), save(wrapped(chunk)));
                    }
                }
            }
            try (SimpleRegionStorage disk = storage(dir.resolve("after"))) {
                store(disk, after);
            }
            list.append(entry.getKey()).append(' ').append(center.x()).append(' ').append(center.z()).append('\n');
            DumpUtil.log("case " + entry.getKey() + " " + center);
        }
        Files.writeString(root.resolve("cases.txt"), list.toString());
    }

    /** The complete chunk behind the read only view generation sees. */
    private static ChunkAccess wrapped(final ChunkAccess chunk) {
        return chunk instanceof ImposterProtoChunk full ? full.getWrapped() : chunk;
    }

    private static void store(final SimpleRegionStorage disk, final Map<ChunkPos, CompoundTag> chunks) {
        chunks.forEach((pos, tag) -> disk.write(pos, tag.copy()).join());
        disk.synchronize(true).join();
    }
}
