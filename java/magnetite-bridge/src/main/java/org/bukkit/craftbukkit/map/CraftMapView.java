// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.map;

import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.map.MapView;
import org.jspecify.annotations.Nullable;

/** A map with the Minecraft data plugins draw on. */
public abstract class CraftMapView implements MapView {

    /** The map data plugins share with the server. */
    protected volatile @Nullable MapItemSavedData worldMap;

    /** Tells whether players see different pictures. */
    protected abstract boolean isContextual();

    /** Draws the map for a player. */
    public abstract RenderData render(CraftPlayer player);
}
