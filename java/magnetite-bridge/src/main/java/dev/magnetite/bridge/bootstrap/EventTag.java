package dev.magnetite.bridge.bootstrap;

import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Collection;
import java.util.List;
import org.bukkit.Keyed;
import org.bukkit.Registry;
import org.jspecify.annotations.Nullable;

/** A tag a bootstrapper names before the tags are loaded. */
public record EventTag<T extends Keyed>(TagKey<T> tagKey) implements Tag<T> {

    private @Nullable Tag<T> loaded() {
        Registry<T> registry = RegistryAccess.registryAccess().getRegistry(registryKey());
        return registry.hasTag(tagKey) ? registry.getTag(tagKey) : null;
    }

    @Override
    public RegistryKey<T> registryKey() {
        return tagKey.registryKey();
    }

    @Override
    public Collection<TypedKey<T>> values() {
        Tag<T> tag = loaded();
        return tag == null ? List.of() : tag.values();
    }

    @Override
    public Collection<T> resolve() {
        Tag<T> tag = loaded();
        return tag == null ? List.of() : tag.resolve();
    }

    @Override
    public boolean contains(TypedKey<T> key) {
        Tag<T> tag = loaded();
        return tag != null && tag.contains(key);
    }
}
