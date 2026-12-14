package org.bukkit.craftbukkit.util;

import dev.magnetite.bridge.server.MagnetiteUnsafe;

/** The unsafe values under their CraftBukkit name, used only without Mojang's server jar. */
public final class CraftMagicNumbers extends MagnetiteUnsafe {

    /** The single instance, returned by Bukkit getUnsafe. */
    public static final CraftMagicNumbers INSTANCE = new CraftMagicNumbers();

    private CraftMagicNumbers() {
    }
}
