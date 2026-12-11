package dev.magnetite.extractor;

import java.util.List;
import java.util.concurrent.Executor;
import java.util.stream.Stream;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.LayeredRegistryAccess;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.component.DataComponentInitializers;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.packs.PackResources;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.PackRepository;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.CloseableResourceManager;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.level.WorldDataConfiguration;

/** Loads vanilla registries and the data pack like a dedicated server does. */
public final class VanillaContext implements AutoCloseable {
    private final CloseableResourceManager resources;
    private final LayeredRegistryAccess<RegistryLayer> registries;

    private VanillaContext(CloseableResourceManager resources, LayeredRegistryAccess<RegistryLayer> registries) {
        this.resources = resources;
        this.registries = registries;
    }

    /** Bootstraps vanilla and loads the vanilla data pack. */
    public static VanillaContext load() {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();

        PackRepository packs = ServerPacksSource.createVanillaTrustedRepository();
        MinecraftServer.configurePackRepository(packs, WorldDataConfiguration.DEFAULT, true, false);
        List<PackResources> opened = packs.openAllSelected();
        CloseableResourceManager resources = new MultiPackResourceManager(PackType.SERVER_DATA, opened);

        LayeredRegistryAccess<RegistryLayer> initial = RegistryLayer.createRegistryAccess();
        List<Registry.PendingTags<?>> staticTags =
                TagLoader.loadTagsForExistingRegistries(resources, initial.getLayer(RegistryLayer.STATIC));
        RegistryAccess.Frozen worldLoadContext = initial.getAccessForLoading(RegistryLayer.WORLD);
        List<HolderLookup.RegistryLookup<?>> worldContext = TagLoader.buildUpdatedLookups(worldLoadContext, staticTags);

        Executor direct = Runnable::run;
        RegistryAccess.Frozen world =
                RegistryDataLoader.load(resources, worldContext, RegistryDataLoader.WORLD_REGISTRIES, direct).join();
        List<HolderLookup.RegistryLookup<?>> dimensionContext =
                Stream.concat(worldContext.stream(), world.listRegistries()).toList();
        RegistryAccess.Frozen dimensions =
                RegistryDataLoader.load(resources, dimensionContext, RegistryDataLoader.DIMENSION_REGISTRIES, direct).join();

        LayeredRegistryAccess<RegistryLayer> full = initial.replaceFrom(RegistryLayer.WORLD, world, dimensions);
        // Bind data-pack tags to static registries.
        staticTags.forEach(Registry.PendingTags::apply);
        // Bind default item components, which item stack codecs need.
        BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(full.compositeAccess())
                .forEach(DataComponentInitializers.PendingComponents::apply);
        return new VanillaContext(resources, full);
    }

    /** All loaded registry layers. */
    public LayeredRegistryAccess<RegistryLayer> registries() {
        return registries;
    }

    @Override
    public void close() {
        resources.close();
    }
}
