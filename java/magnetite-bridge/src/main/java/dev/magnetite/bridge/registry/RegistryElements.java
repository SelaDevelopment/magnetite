package dev.magnetite.bridge.registry;

import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.key.Keyed;
import org.bukkit.Registry;

/** The key and tag checks of registry elements, shared by every registry entry the bridge makes. */
public final class RegistryElements {

    private RegistryElements() {
    }

    /** Tells whether an entry is identified by a key. */
    public static boolean is(Keyed entry, Key key) {
        return entry.key().asString().equals(key.asString());
    }

    /** Tells whether an entry is identified by a typed key. */
    public static boolean is(Keyed entry, TypedKey<?> key) {
        return is(entry, key.key());
    }

    /** Tells whether a tag of the registry of the entry holds it, false for a tag Rust did not send. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static boolean is(Keyed entry, TagKey<?> tag) {
        RegistryKey registryKey = tag.registryKey();
        Registry registry = RegistryAccess.registryAccess().getRegistry(registryKey);
        TagKey raw = tag;
        return registry.hasTag(raw) && registry.getTag(raw).contains(TypedKey.create(registryKey, entry.key()));
    }
}
