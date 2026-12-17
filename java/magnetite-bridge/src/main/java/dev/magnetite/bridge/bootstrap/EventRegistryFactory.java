package dev.magnetite.bridge.bootstrap;

import dev.magnetite.bridge.registry.RegistryHolders;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.RegistryBuilderFactory;
import io.papermc.paper.registry.RegistryElement;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.RegistryBuilderProvider;
import io.papermc.paper.registry.event.RegistryFactory;
import io.papermc.paper.registry.holder.RegistryHolder;
import io.papermc.paper.registry.set.RegistryHolderSetBuilder;
import io.papermc.paper.registry.set.RegistrySetProvider;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.function.Consumer;
import org.bukkit.Keyed;

/** Hands out tags and holders while the registries load. */
enum EventRegistryFactory implements RegistryFactory {
    INSTANCE;

    @Override
    public <V extends Keyed> Tag<V> getOrCreateTag(TagKey<V> tagKey) {
        return new EventTag<>(tagKey);
    }

    @Override
    public <V extends Keyed & RegistryElement.Buildable<V, E, B>, E, B extends RegistryBuilder<V>>
            RegistryHolder.Reference<V, E> getOrCreateReferenceHolder(TypedKey<V> key) {
        return RegistryHolders.reference(key);
    }

    @Override
    public <V extends Keyed & RegistryElement.Inlineable<V, E, B>, E, B extends RegistryBuilder<V>>
            RegistryHolder.Inlined<V, E> createInlinedHolder(RegistryKey<V> registryKey,
            Consumer<RegistryBuilderFactory<V, ? extends B>> value) {
        return RegistryHolders.inlined(registryKey, RegistryBuilderProvider.instance().create(registryKey, value));
    }

    @Override
    public <V extends Keyed & RegistryElement.Inlineable<V, E, B>, E, B extends RegistryBuilder<V>>
            RegistryHolderSetBuilder<V, E, B> createSetBuilder(RegistryKey<V> registryKey) {
        return RegistrySetProvider.instance().registryHolderSetBuilder(registryKey);
    }
}
