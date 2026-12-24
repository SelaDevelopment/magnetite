package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.server.MagnetiteServer;
import io.papermc.paper.configuration.WorldConfiguration;
import io.papermc.paper.world.PaperWorldLoader;
import io.papermc.paper.world.saveddata.PaperLevelOverrides;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.levelgen.WorldDimensions;
import net.minecraft.world.level.levelgen.WorldGenSettings;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.minecraft.world.level.storage.SavedDataStorage;
import net.minecraft.world.level.storage.ServerLevelData;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.WorldCreator;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.ChunkGenerator;
import org.jspecify.annotations.Nullable;

/** The levels that plugins make for a short time. */
public final class TemporaryLevels {

    private TemporaryLevels() {
    }

    /** The added fields. */
    private static final class Fields {

        static final VarHandle DATA;
        static final VarHandle OVERRIDES;
        static final VarHandle SETTINGS;
        static final VarHandle CONFIG;

        static {
            try {
                MethodHandles.Lookup own = MethodHandles.privateLookupIn(ServerLevel.class, MethodHandles.lookup());
                DATA = own.findVarHandle(ServerLevel.class, "serverLevelData", ServerLevelData.class);
                OVERRIDES = own.findVarHandle(ServerLevel.class, "serverLevelData", PaperLevelOverrides.class);
                SETTINGS = own.findVarHandle(ServerLevel.class, "worldGenSettings", WorldGenSettings.class);
                CONFIG = MethodHandles.privateLookupIn(Level.class, MethodHandles.lookup())
                        .findVarHandle(Level.class, "paperConfig", WorldConfiguration.class);
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    /** Gives a level what plugins read to make another one like it. */
    static void describe(ServerLevel level, PaperLevelOverrides data, World world) {
        Fields.DATA.set(level, data);
        Fields.OVERRIDES.set(level, data);
        Fields.SETTINGS.set(level, new WorldGenSettings(
                new WorldOptions(world.getSeed(), world.canGenerateStructures(), false), null));
        Fields.CONFIG.set(level, new WorldConfiguration());
    }

    /** Returns the dimensions of generator settings. Those of Mojang's jar load when a plugin asks for them. */
    public static WorldDimensions dimensions(@Nullable WorldDimensions own) {
        return own != null ? own : WorldPresets.createNormalWorldDimensions(VanillaRuntime.registries());
    }

    /** Fills a level that a plugin makes with a world Rust generates. */
    @SuppressWarnings("deprecation")
    public static void open(ServerLevel level, WorldGenSettings settings, World.Environment environment,
            ChunkGenerator generator, BiomeProvider provider, SavedDataStorage storage,
            PaperWorldLoader.LoadedWorldData loaded) {
        World like = loaded.levelOverrides().world();
        WorldCreator creator = new WorldCreator("temporary").type(like.getWorldType())
                .seed(settings.options().seed()).generateStructures(settings.options().generateStructures())
                .environment(environment).generator(generator).biomeProvider(provider);
        CraftWorld world = (CraftWorld) ((MagnetiteServer) Bukkit.getServer()).openTemporary(creator);
        ServerLevel source = world.getHandle();
        copy(Level.class, source, level);
        copy(ServerLevel.class, source, level);
        ((LiveChunks) source.getChunkSource()).keep(storage);
    }

    /** Removes the world of a level that a plugin closes. */
    static void close(CraftWorld world) {
        ((MagnetiteServer) Bukkit.getServer()).closeTemporary(world);
    }

    private static void copy(Class<?> type, ServerLevel from, ServerLevel to) {
        try {
            for (Field field : type.getDeclaredFields()) {
                if (!Modifier.isStatic(field.getModifiers())) {
                    field.setAccessible(true);
                    field.set(to, field.get(from));
                }
            }
        } catch (IllegalAccessException e) {
            throw new IllegalStateException("Cannot fill the level", e);
        }
    }
}
