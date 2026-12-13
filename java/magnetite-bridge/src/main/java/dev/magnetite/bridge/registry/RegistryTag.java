package dev.magnetite.bridge.registry;

import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;

/** A Paper registry tag from the Rust tag snapshot, a fixed list of member keys. */
final class RegistryTag<T extends Keyed> implements Tag<T> {

    private final TagKey<T> tagKey;
    private final List<TypedKey<T>> values;

    RegistryTag(RegistryKey<T> registry, NamespacedKey key, List<NamespacedKey> members) {
        this.tagKey = TagKey.create(registry, key);
        List<TypedKey<T>> keys = new ArrayList<>(members.size());
        for (NamespacedKey member : members) {
            keys.add(TypedKey.create(registry, member));
        }
        this.values = List.copyOf(keys);
    }

    @Override
    public TagKey<T> tagKey() {
        return tagKey;
    }

    @Override
    public RegistryKey<T> registryKey() {
        return tagKey.registryKey();
    }

    @Override
    public Collection<TypedKey<T>> values() {
        return values;
    }

    @Override
    public Collection<T> resolve() {
        Registry<T> registry = RegistryAccess.registryAccess().getRegistry(registryKey());
        List<T> out = new ArrayList<>(values.size());
        for (TypedKey<T> key : values) {
            T value = registry.get(key.key());
            if (value != null) {
                out.add(value);
            }
        }
        return out;
    }

    @Override
    public boolean contains(TypedKey<T> key) {
        String name = key.key().asString();
        for (TypedKey<T> value : values) {
            if (value.key().asString().equals(name)) {
                return true;
            }
        }
        return false;
    }

    @Override
    public String toString() {
        return "Tag[" + tagKey.key() + "]";
    }
}
