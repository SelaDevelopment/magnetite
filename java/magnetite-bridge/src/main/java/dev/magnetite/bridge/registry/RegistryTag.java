package dev.magnetite.bridge.registry;

import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;

/** A Paper registry tag from the Rust tag snapshot. */
final class RegistryTag<T extends Keyed> implements Tag<T>, org.bukkit.Tag<T> {

    private final TagKey<T> tagKey;
    private final List<NamespacedKey> members;
    private final List<TypedKey<T>> values;
    private final Set<String> names = new HashSet<>();

    RegistryTag(RegistryKey<T> registry, NamespacedKey key, List<NamespacedKey> members) {
        this.tagKey = TagKey.create(registry, key);
        this.members = members;
        List<TypedKey<T>> keys = new ArrayList<>(members.size());
        for (NamespacedKey member : members) {
            keys.add(TypedKey.create(registry, member));
            names.add(member.toString());
        }
        this.values = List.copyOf(keys);
    }

    /** True while the server still has the tag with these members. */
    boolean holds(List<NamespacedKey> now) {
        return members.equals(now);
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
        return names.contains(key.key().asString());
    }

    @Override
    public boolean isTagged(T value) {
        return names.contains(value.getKey().toString());
    }

    @Override
    public Set<T> getValues() {
        return Set.copyOf(resolve());
    }

    @Override
    public NamespacedKey getKey() {
        return new NamespacedKey(tagKey.key().namespace(), tagKey.key().value());
    }

    @Override
    public String toString() {
        return "Tag[" + tagKey.key() + "]";
    }
}
