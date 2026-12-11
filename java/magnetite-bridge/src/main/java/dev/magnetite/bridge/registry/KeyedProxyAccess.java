package dev.magnetite.bridge.registry;

import org.bukkit.NamespacedKey;
import org.bukkit.block.Biome;
import org.jspecify.annotations.Nullable;

/** Entry points into the proxy entries for other bridge packages. */
public final class KeyedProxyAccess {

    private static volatile @Nullable Biome custom;

    private KeyedProxyAccess() {
    }

    /** Returns the legacy custom biome placeholder that paper-api asks for. */
    public static synchronized Biome customBiome() {
        Biome biome = custom;
        if (biome == null) {
            biome = KeyedProxy.create(Biome.class, NamespacedKey.minecraft("custom"), -1, "biome");
            custom = biome;
        }
        return biome;
    }
}
