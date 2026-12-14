package dev.magnetite.bridge.vanilla;

import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import org.bukkit.NamespacedKey;

/** Finds entries of Minecraft registries by their Bukkit keys and back. */
public final class Keys {

    private Keys() {
    }

    /** Returns the key of a registered value. */
    public static <T> NamespacedKey of(Registry<T> registry, T value) {
        Identifier id = registry.getKey(value);
        if (id == null) {
            throw new IllegalArgumentException(value + " is not registered");
        }
        return new NamespacedKey(id.getNamespace(), id.getPath());
    }

    /** Returns the value of a key. */
    public static <T> T find(Registry<T> registry, NamespacedKey key) {
        return registry.getOptional(Identifier.fromNamespaceAndPath(key.getNamespace(), key.getKey()))
                .orElseThrow(() -> new IllegalArgumentException("Minecraft has no " + key));
    }
}
