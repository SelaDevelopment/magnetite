package org.bukkit.craftbukkit.entity;

import dev.magnetite.bridge.entity.PlayerApi;
import org.bukkit.permissions.PermissibleBase;
import org.jspecify.annotations.Nullable;

/** CraftBukkit shaped parent of the player class. */
public abstract class CraftHumanEntity extends PlayerApi {

    /** The permissible all checks go through. Subclasses set it, plugins may swap it. */
    protected volatile @Nullable PermissibleBase perm;

    /** Creates the entity. The subclass sets the permissible once it is fully built. */
    protected CraftHumanEntity() {
    }
}
