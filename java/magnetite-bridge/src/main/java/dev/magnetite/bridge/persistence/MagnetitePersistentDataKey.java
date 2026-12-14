package dev.magnetite.bridge.persistence;

import io.papermc.paper.persistence.PersistentDataKey;
import java.util.Objects;
import org.bukkit.NamespacedKey;
import org.bukkit.persistence.PersistentDataType;

/** A persistent data key with the type of its value. */
public record MagnetitePersistentDataKey<C>(NamespacedKey key, PersistentDataType<?, C> dataType)
        implements PersistentDataKey<C> {

    /** Checks that both parts are given. */
    public MagnetitePersistentDataKey {
        Objects.requireNonNull(key, "The key cannot be null");
        Objects.requireNonNull(dataType, "The type cannot be null");
    }
}
