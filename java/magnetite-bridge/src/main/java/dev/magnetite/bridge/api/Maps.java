package dev.magnetite.bridge.api;

import dev.magnetite.api.map.MapService;
import dev.magnetite.bridge.map.MagnetiteMapView;
import org.bukkit.Bukkit;
import org.bukkit.map.MapView;

/** The map service over the saved maps in Rust. */
final class Maps implements MapService {

    private static MagnetiteMapView view(MapView map) {
        if (map instanceof MagnetiteMapView view) {
            return view;
        }
        throw new IllegalArgumentException("Not a map of this server");
    }

    @Override
    public boolean draw(MapView map, int x, int y, int width, int height, byte[] colors) {
        if (!Bukkit.isPrimaryThread()) {
            throw new IllegalStateException("Maps are drawn on the Server thread");
        }
        if (x < 0 || y < 0 || width < 1 || height < 1 || width > SIZE - x || height > SIZE - y) {
            throw new IllegalArgumentException(width + " by " + height + " pixels at " + x + " " + y + " leave the map");
        }
        if (colors.length != width * height) {
            throw new IllegalArgumentException("Got " + colors.length + " colors for " + width + " by " + height + " pixels");
        }
        return view(map).draw(x, y, width, height, colors);
    }

    @Override
    public byte[] colors(MapView map) {
        return view(map).colors();
    }
}
