package dev.magnetite.bridge.map;

import java.awt.Color;
import org.bukkit.map.MapPalette;

/** Remembers the map color of each color a plugin draws, so pictures are matched quickly. */
public final class MapColors implements MapPalette.MapColorCache {

    // The first four colors are transparent.
    private static final int FIRST = 4;
    private static final int COLORS = count();

    // One byte for each color, zero while it is not known yet.
    private static final class Known {
        static final byte[] MATCHES = new byte[1 << 24];
    }

    private final int[] palette = new int[COLORS];

    private MapColors() {
        for (int i = 0; i < COLORS; i++) {
            palette[i] = color(i).getRGB();
        }
    }

    /** Gives the API the cache, once for each server. */
    @SuppressWarnings({"deprecation", "removal"})
    public static void install() {
        try {
            MapPalette.setMapColorCache(new MapColors());
        } catch (IllegalStateException ignored) {
            // A server started before in this process set it.
        }
    }

    @SuppressWarnings({"deprecation", "removal"})
    private static Color color(int index) {
        return MapPalette.getColor((byte) index);
    }

    private static int count() {
        int n = FIRST;
        while (n < 256) {
            try {
                color(n);
            } catch (IndexOutOfBoundsException end) {
                break;
            }
            n++;
        }
        return n;
    }

    @Override
    public boolean isCached() {
        return true;
    }

    @Override
    public byte matchColor(Color color) {
        if (color.getAlpha() < 128) {
            return 0;
        }
        int rgb = color.getRGB() & 0xFFFFFF;
        byte known = Known.MATCHES[rgb];
        if (known == 0) {
            known = nearest(rgb);
            Known.MATCHES[rgb] = known;
        }
        return known;
    }

    // The closest color with red and blue weighted by how red both are.
    private byte nearest(int rgb) {
        int r = rgb >> 16 & 0xFF;
        int g = rgb >> 8 & 0xFF;
        int b = rgb & 0xFF;
        int best = 0;
        long least = Long.MAX_VALUE;
        for (int i = FIRST; i < COLORS; i++) {
            int c = palette[i];
            int red = c >> 16 & 0xFF;
            long dr = r - red;
            long dg = g - (c >> 8 & 0xFF);
            long db = b - (c & 0xFF);
            long sum = r + red;
            long far = (1024 + sum) * dr * dr + 2048 * dg * dg + (1024 + 510 - sum) * db * db;
            if (far < least) {
                least = far;
                best = i;
            }
        }
        return (byte) best;
    }
}
