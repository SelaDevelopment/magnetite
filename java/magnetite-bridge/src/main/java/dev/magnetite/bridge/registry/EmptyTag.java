package dev.magnetite.bridge.registry;

import java.util.Set;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;
import org.bukkit.Tag;

/** A tag with no members, used for tags Rust does not send and on a version 1 table. */
public final class EmptyTag<T extends Keyed> implements Tag<T> {

    private final NamespacedKey key;

    /** Creates the tag. */
    public EmptyTag(NamespacedKey key) {
        this.key = key;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean isTagged(T item) {
        return false;
    }

    @Override
    public Set<T> getValues() {
        return Set.of();
    }

    @Override
    public String toString() {
        return "Tag[" + key + "]";
    }
}
