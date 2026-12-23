package dev.magnetite.api.map;

import org.bukkit.map.MapView;

/** Draws straight on the saved colors of maps. Server thread only. */
public interface MapService {

    /** Pixels along one side of a map. */
    int SIZE = 128;

    /** Draws rows of map colors at a place and returns true when a pixel changed. */
    boolean draw(MapView map, int x, int y, int width, int height, byte[] colors);

    /** Draws a whole map. */
    default boolean draw(MapView map, byte[] colors) {
        return draw(map, 0, 0, SIZE, SIZE, colors);
    }

    /** Returns a copy of the saved colors row by row. */
    byte[] colors(MapView map);
}
