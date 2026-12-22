package dev.magnetite.bridge.vanilla;

import java.util.HashMap;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.dimension.LevelStem;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;
import org.bukkit.Bukkit;

/** What Minecraft generates the land of a world with. */
public record Generation(ChunkGenerator generator, RandomState random) {

    static Generation of(WorldLevel level) {
        HolderLookup.Provider registries = level.registryAccess();
        LevelStem stem = WorldPresets.createNormalWorldDimensions(registries)
                .get(switch (level.getWorld().getEnvironment()) {
                    case NETHER -> LevelStem.NETHER;
                    case THE_END -> LevelStem.END;
                    default -> LevelStem.OVERWORLD;
                }).orElseThrow();
        return new Generation(stem.generator(), RandomState.createForGenerator(
                registries.lookupOrThrow(Registries.NOISE), level.getSeed(), stem.generator(), level));
    }

    /** Reads the structure templates of the server. */
    public static StructureTemplateManager templates(MinecraftServer server) {
        LevelStorageSource.LevelStorageAccess files = Players.allocate(LevelStorageSource.LevelStorageAccess.class);
        WorldLevel.set(LevelStorageSource.LevelStorageAccess.class, "levelDirectory", files,
                new LevelStorageSource.LevelDirectory(Bukkit.getWorlds().getFirst().getWorldFolder().toPath()));
        WorldLevel.set(LevelStorageSource.LevelStorageAccess.class, "resources", files, new HashMap<>());
        return new StructureTemplateManager(LazyRegistries.resources(), files, server.getFixerUpper(),
                server.registryAccess().lookupOrThrow(Registries.BLOCK));
    }
}
