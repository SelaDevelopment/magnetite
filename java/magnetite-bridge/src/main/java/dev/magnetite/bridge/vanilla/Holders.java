package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.registry.MagnetiteRegistryAccess;
import net.kyori.adventure.key.Key;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;

/** Finds the registry holder of a Bukkit value and back. */
public final class Holders {

    private Holders() {
    }

    /** Returns the holder of a Bukkit value. */
    public static <M> Holder<M> minecraft(Keyed value, ResourceKey<? extends Registry<M>> registry) {
        Key key = value.key();
        return VanillaRuntime.registries().lookupOrThrow(registry).getOrThrow(ResourceKey.create(registry,
                Identifier.fromNamespaceAndPath(key.namespace(), key.value())));
    }

    /** Returns the holder of a Bukkit value in a registry of a name. */
    public static Holder<?> minecraft(Keyed value, String registry) {
        ResourceKey<Registry<Object>> key = ResourceKey.createRegistryKey(Identifier.withDefaultNamespace(registry));
        return minecraft(value, key);
    }

    private static NamespacedKey key(Holder<?> holder) {
        Identifier id = holder.unwrapKey()
                .orElseThrow(() -> new IllegalArgumentException(holder + " is not registered")).identifier();
        return new NamespacedKey(id.getNamespace(), id.getPath());
    }

    /** Returns the Bukkit value of a holder in a registry. */
    @SuppressWarnings("unchecked")
    public static <B extends Keyed> B bukkit(Holder<?> holder, ResourceKey<? extends Registry<?>> registry) {
        return (B) MagnetiteRegistryAccess.named(registry.identifier().getPath()).getOrThrow(key(holder));
    }

    /** Returns the Bukkit value of a holder. */
    public static <B extends Keyed> B bukkit(Holder<?> holder, Class<B> type) {
        return MagnetiteRegistryAccess.of(type).getOrThrow(key(holder));
    }
}
