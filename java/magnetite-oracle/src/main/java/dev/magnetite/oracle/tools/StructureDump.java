package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Predicate;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeSource;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.levelgen.synth.NormalNoise;
import net.minecraft.world.level.storage.LevelStorageSource;

/** Dumps structure starts with piece boxes, stronghold ring positions and locate results. */
public final class StructureDump {
    private StructureDump() {}

    /** Entry point. */
    public static void run(String[] args) throws Exception {
        String dim = args[0];
        long seed = Long.parseLong(args[1]);
        int radius = Integer.parseInt(args[2]);
        int dimMinY = dim.equals("overworld") ? -64 : 0;
        int dimHeight = dim.equals("overworld") ? 384 : 256;

        try (VanillaContext ctx = VanillaContext.load()) {
            ResourceKey<Level> levelKey = dim.equals("overworld") ? Level.OVERWORLD : dim.equals("nether") ? Level.NETHER : Level.END;
            RegistryAccess access = ctx.registries().compositeAccess();
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            Holder<NoiseGeneratorSettings> settingsHolder = access.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(dim)));
            BiomeSource biomeSource;
            if (dim.equals("end")) {
                biomeSource = TheEndBiomeSource.create(access.lookupOrThrow(Registries.BIOME));
            } else {
                Holder<MultiNoiseBiomeSourceParameterList> preset = access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                    .getOrThrow(dim.equals("nether") ? MultiNoiseBiomeSourceParameterLists.NETHER : MultiNoiseBiomeSourceParameterLists.OVERWORLD);
                biomeSource = MultiNoiseBiomeSource.createFromPreset(preset);
            }
            NoiseBasedChunkGenerator generator = new NoiseBasedChunkGenerator(biomeSource, settingsHolder);
            LevelHeightAccessor accessor = LevelHeightAccessor.create(dimMinY, dimHeight);
            RandomState rs = RandomState.createForGenerator(noises, seed, generator, accessor);
            ChunkGeneratorStructureState state = ChunkGeneratorStructureState.createForNormal(
                rs, seed, new ChunkPos(0, 0), biomeSource, access.lookupOrThrow(Registries.STRUCTURE_SET));

            Field rm = VanillaContext.class.getDeclaredField("resources");
            rm.setAccessible(true);
            ResourceManager resources = (ResourceManager) rm.get(ctx);
            Path tmp = Files.createTempDirectory("structdump");
            LevelStorageSource.LevelStorageAccess storage = LevelStorageSource.createDefault(tmp).createAccess("w");
            StructureTemplateManager templates = new StructureTemplateManager(resources, storage, DataFixers.getDataFixer(), BuiltInRegistries.BLOCK);

            Climate.Sampler climate = rs.createClimateSampler(SamplerContext.builder().enableCaches().build());
            StringBuilder out = new StringBuilder();
            long t0 = System.nanoTime();
            int starts = 0;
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
                            starts += tryGenerate(out, structures.get(0), access, levelKey, generator, biomeSource, climate, rs, templates, seed, cx, cz, accessor);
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
                            int n = tryGenerate(out, selected, access, levelKey, generator, biomeSource, climate, rs, templates, seed, cx, cz, accessor);
                            if (n > 0) {
                                starts += n;
                                break;
                            }
                            options.remove(index);
                            total -= selected.weight();
                        }
                    }
                }
            }
            long ms = (System.nanoTime() - t0) / 1_000_000;
            // stronghold rings
            for (Holder<StructureSet> set : state.possibleStructureSets()) {
                if (set.value().placement() instanceof ConcentricRingsStructurePlacement rings) {
                    for (ChunkPos p : state.getRingPositionsFor(rings)) {
                        out.append("ring ").append(p.x()).append(' ').append(p.z()).append('\n');
                    }
                }
            }
            String suffix = dim + "_" + seed + "_" + radius;
            Path file = Path.of("oracle", "worldgen", "structures_" + suffix + ".txt");
            Files.createDirectories(file.getParent());
            Files.writeString(file, out.toString());
            DumpUtil.log("structures " + suffix + " starts=" + starts + " ms=" + ms);
        }
    }

    private static int tryGenerate(
        StringBuilder out,
        StructureSet.StructureSelectionEntry entry,
        RegistryAccess access,
        ResourceKey<Level> level,
        NoiseBasedChunkGenerator generator,
        BiomeSource biomeSource,
        Climate.Sampler climate,
        RandomState rs,
        StructureTemplateManager templates,
        long seed,
        int cx,
        int cz,
        LevelHeightAccessor accessor
    ) {
        Structure structure = entry.structure().value();
        Predicate<Holder<Biome>> valid = structure.biomes()::contains;
        StructureStart start = structure.generate(
            entry.structure(), level, access, generator, biomeSource, climate, rs, templates, seed, new ChunkPos(cx, cz), accessor, valid);
        if (start == null) {
            return 0;
        }
        String id = entry.structure().unwrapKey().get().identifier().toString();
        BoundingBox bb = start.getBoundingBox();
        List<StructurePiece> pieces = start.getPieces();
        out.append("start ").append(id).append(' ').append(cx).append(' ').append(cz).append(' ').append(pieces.size())
            .append(' ').append(box(bb)).append('\n');
        for (StructurePiece p : pieces) {
            String type = BuiltInRegistries.STRUCTURE_PIECE.getKey(p.getType()).getPath();
            out.append("piece ").append(type).append(' ').append(box(p.getBoundingBox())).append(' ')
                .append(p.getOrientation() == null ? "-" : p.getOrientation().getName()).append(' ')
                .append(p.getGenDepth()).append('\n');
        }
        return 1;
    }

    private static String box(BoundingBox b) {
        return b.minX() + " " + b.minY() + " " + b.minZ() + " " + b.maxX() + " " + b.maxY() + " " + b.maxZ();
    }
}
