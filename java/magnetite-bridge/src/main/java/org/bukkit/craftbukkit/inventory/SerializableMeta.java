package org.bukkit.craftbukkit.inventory;

import dev.magnetite.bridge.inventory.SavedMeta;
import java.util.Map;
import org.bukkit.configuration.serialization.ConfigurationSerializable;
import org.bukkit.configuration.serialization.SerializableAs;
import org.jspecify.annotations.Nullable;

/** Reads item meta from configuration files. */
@SerializableAs("ItemMeta")
public final class SerializableMeta implements ConfigurationSerializable {

    private SerializableMeta() {
    }

    /** Reads a saved meta. */
    public static @Nullable ConfigurationSerializable deserialize(Map<String, Object> saved) {
        return SavedMeta.read(saved);
    }

    @Override
    public Map<String, Object> serialize() {
        throw new UnsupportedOperationException("A meta is read by this class and never written");
    }
}
