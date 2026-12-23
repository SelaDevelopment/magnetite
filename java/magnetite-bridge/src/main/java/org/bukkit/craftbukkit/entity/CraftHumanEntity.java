package org.bukkit.craftbukkit.entity;

import dev.magnetite.bridge.entity.PlayerApi;
import net.minecraft.world.entity.player.Player;
import org.bukkit.permissions.PermissibleBase;
import org.jspecify.annotations.Nullable;

/** CraftBukkit shaped parent of the player class. */
public abstract class CraftHumanEntity extends PlayerApi {

    /** The permissible all checks go through. Subclasses set it. */
    protected volatile @Nullable PermissibleBase perm;

    /** Creates the entity. The subclass sets the permissible once it is fully built. */
    protected CraftHumanEntity() {
    }

    /** Returns the Minecraft player. */
    public abstract Player getHandle();
}
