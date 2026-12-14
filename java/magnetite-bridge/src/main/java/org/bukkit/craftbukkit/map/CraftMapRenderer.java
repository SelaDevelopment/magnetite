package org.bukkit.craftbukkit.map;

import dev.magnetite.bridge.map.MagnetiteMapView;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import org.bukkit.entity.Player;
import org.bukkit.map.MapCanvas;
import org.bukkit.map.MapRenderer;
import org.bukkit.map.MapView;
import org.jspecify.annotations.Nullable;

/** The renderer every map starts with, which shows the saved colors and markers. */
public class CraftMapRenderer extends MapRenderer {

    private final @Nullable MapItemSavedData worldMap;

    /** Shows the colors of Minecraft map data. */
    public CraftMapRenderer(MapItemSavedData worldMap) {
        super(false);
        this.worldMap = worldMap;
    }

    /** Shows what the server saved for the map of the view. */
    public CraftMapRenderer() {
        super(false);
        this.worldMap = null;
    }

    @Override
    public void render(MapView map, MapCanvas canvas, Player player) {
        MagnetiteMapView.drawSaved(map, canvas, worldMap == null ? null : worldMap.colors);
    }
}
