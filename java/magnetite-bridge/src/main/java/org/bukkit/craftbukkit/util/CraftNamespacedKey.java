package org.bukkit.craftbukkit.util;

import net.minecraft.resources.Identifier;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** Converts between Bukkit keys and Minecraft identifiers. */
public final class CraftNamespacedKey {

    private CraftNamespacedKey() {
    }

    /** Returns the identifier of a key. */
    public static Identifier toMinecraft(NamespacedKey key) {
        return Identifier.fromNamespaceAndPath(key.getNamespace(), key.getKey());
    }

    /** Returns the key of an identifier. */
    public static NamespacedKey fromMinecraft(Identifier id) {
        return new NamespacedKey(id.getNamespace(), id.getPath());
    }

    /** Reads a key from text. */
    public static NamespacedKey fromString(String text) {
        return fromMinecraft(Identifier.parse(text));
    }

    /** Reads a key from text. */
    public static @Nullable NamespacedKey fromStringOrNull(@Nullable String text) {
        Identifier id = text == null || text.isEmpty() ? null : Identifier.tryParse(text);
        return id == null ? null : fromMinecraft(id);
    }
}
