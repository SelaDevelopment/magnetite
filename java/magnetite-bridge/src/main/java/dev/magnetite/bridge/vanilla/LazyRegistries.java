package dev.magnetite.bridge.vanilla;

import java.util.List;
import java.util.Optional;
import java.util.stream.Stream;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.server.packs.resources.ResourceManager;
import org.jspecify.annotations.Nullable;

/** The registries clients get and those only a server has. The latter load when a plugin asks for one. */
final class LazyRegistries implements RegistryAccess.Frozen {

    /** The data of Mojang's jar. */
    private static final class Resources {

        static final ResourceManager VANILLA = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()));
    }

    private final RegistryAccess.Frozen shared;
    private final List<RegistryDataLoader.RegistryData<?>> missing;
    private RegistryAccess.@Nullable Frozen loaded;

    LazyRegistries(RegistryAccess.Frozen shared) {
        this.shared = shared;
        this.missing = RegistryDataLoader.WORLD_REGISTRIES.stream()
                .filter(data -> shared.lookup(data.key()).isEmpty()).toList();
    }

    /** Returns the data of Mojang's jar. */
    static ResourceManager resources() {
        return Resources.VANILLA;
    }

    private synchronized RegistryAccess.Frozen loaded() {
        RegistryAccess.Frozen known = loaded;
        if (known == null) {
            known = RegistryDataLoader.load(resources(), List.copyOf(shared.listRegistries().toList()), missing,
                    Runnable::run).join();
            loaded = known;
        }
        return known;
    }

    /** Returns the registries clients get along with those only a server has. */
    RegistryAccess.Frozen all() {
        return new RegistryAccess.ImmutableRegistryAccess(Stream.concat(shared.registries(), loaded().registries()))
                .freeze();
    }

    @Override
    public <E> Optional<Registry<E>> lookup(ResourceKey<? extends Registry<? extends E>> key) {
        Optional<Registry<E>> found = shared.lookup(key);
        return found.isPresent() || missing.stream().noneMatch(data -> data.key().equals(key))
                ? found : loaded().lookup(key);
    }

    @Override
    public Stream<RegistryAccess.RegistryEntry<?>> registries() {
        return shared.registries();
    }
}
