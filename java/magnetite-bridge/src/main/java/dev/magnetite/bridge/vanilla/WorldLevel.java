package dev.magnetite.bridge.vanilla;

import java.lang.reflect.Field;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.util.RandomSource;
import net.minecraft.world.attribute.EnvironmentAttributeSystem;
import net.minecraft.world.damagesource.DamageSources;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.saveddata.maps.MapId;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import org.bukkit.NamespacedKey;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.util.CraftMagicNumbers;
import org.jspecify.annotations.Nullable;

/** The Minecraft level of a world, which asks the Bukkit world for what Rust keeps. */
public final class WorldLevel extends ServerLevel {

    private CraftWorld bukkit;
    private RegistryAccess known;

    // Never runs, the bridge allocates levels without a constructor.
    private WorldLevel() {
        super(null, null, null, null, null, null, null, false);
        throw new IllegalStateException();
    }

    /** Returns the level of a world, made again only when the registries changed. */
    public static ServerLevel current(CraftWorld world, @Nullable ServerLevel last) {
        RegistryAccess registries = VanillaRuntime.registries();
        if (last instanceof WorldLevel level && level.known == registries) {
            return level;
        }
        WorldLevel level = Players.allocate(WorldLevel.class);
        level.bukkit = world;
        level.known = registries;
        NamespacedKey key = world.getKey();
        set(Level.class, "dimension", level, ResourceKey.create(Registries.DIMENSION,
                Identifier.fromNamespaceAndPath(key.getNamespace(), key.getKey())));
        set(Level.class, "dimensionTypeRegistration", level,
                registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(switch (world.getEnvironment()) {
                    case NETHER -> BuiltinDimensionTypes.NETHER;
                    case THE_END -> BuiltinDimensionTypes.END;
                    default -> BuiltinDimensionTypes.OVERWORLD;
                }));
        set(Level.class, "registryAccess", level, registries);
        set(Level.class, "damageSources", level, new DamageSources(registries));
        set(Level.class, "palettedContainerFactory", level, PalettedContainerFactory.create(registries));
        set(Level.class, "random", level, RandomSource.create());
        set(ServerLevel.class, "server", level, MinecraftServer.getServer());
        set(ServerLevel.class, "environmentAttributes", level, EnvironmentAttributeSystem.builder()
                .addConstantLayer(level.dimensionType().attributes()).build());
        if (WorldField.added()) {
            set(Level.class, WorldField.NAME, level, world);
        }
        return level;
    }

    /** Sets a field Minecraft keeps private. */
    static void set(Class<?> owner, String name, Object target, Object value) {
        try {
            Field field = owner.getDeclaredField(name);
            field.setAccessible(true);
            field.set(target, value);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot set " + name + " of " + owner.getName(), e);
        }
    }

    /** Returns the Bukkit world. */
    public CraftWorld getWorld() {
        return bukkit;
    }

    @Override
    public FeatureFlagSet enabledFeatures() {
        return FeatureFlags.DEFAULT_FLAGS;
    }

    /** Returns an id from the counter of Rust, for entities plugins make only for packets. */
    @Override
    public int getNextEntityId() {
        return CraftMagicNumbers.INSTANCE.nextEntityId(bukkit);
    }

    @Override
    public BlockState getBlockState(BlockPos pos) {
        return Blocks.state(bukkit.getBlockData(pos.getX(), pos.getY(), pos.getZ()));
    }

    @Override
    public FluidState getFluidState(BlockPos pos) {
        return getBlockState(pos).getFluidState();
    }

    @Override
    public List<ServerPlayer> players() {
        return bukkit.getPlayers().stream().map(p -> ((CraftPlayer) p).getHandle()).toList();
    }

    /** Returns the map data plugins share with the server. */
    @Override
    public @Nullable MapItemSavedData getMapData(MapId id) {
        return SharedMaps.get(id.id());
    }

    @Override
    public long getGameTime() {
        return bukkit.getGameTime();
    }

    @Override
    public int getSeaLevel() {
        return bukkit.getSeaLevel();
    }

    @Override
    public long getSeed() {
        return bukkit.getSeed();
    }

    @Override
    public String toString() {
        return "ServerLevel[" + bukkit.getName() + "]";
    }
}
