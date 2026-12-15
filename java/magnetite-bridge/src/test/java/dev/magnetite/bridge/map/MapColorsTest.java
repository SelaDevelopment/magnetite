package dev.magnetite.bridge.map;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.awt.Color;
import java.lang.reflect.Method;
import java.util.Random;
import org.bukkit.map.MapPalette;
import org.junit.jupiter.api.Test;

/** Checks the remembered map colors against a search of the whole palette. */
class MapColorsTest {

    @SuppressWarnings("removal")
    private static byte searched(Color color) throws ReflectiveOperationException {
        if (color.getAlpha() < 128) {
            return 0;
        }
        Method distance = MapPalette.class.getDeclaredMethod("getDistance", Color.class, Color.class);
        distance.setAccessible(true);
        int best = 0;
        double least = -1;
        for (int i = 4; i < 256; i++) {
            Color entry;
            try {
                entry = MapPalette.getColor((byte) i);
            } catch (IndexOutOfBoundsException end) {
                break;
            }
            double far = (double) distance.invoke(null, color, entry);
            if (far < least || least == -1) {
                least = far;
                best = i;
            }
        }
        return (byte) best;
    }

    @Test
    @SuppressWarnings("removal")
    void matchesAreTheNearestColors() throws ReflectiveOperationException {
        MapColors.install();
        Random random = new Random(7);
        for (int i = 0; i < 2000; i++) {
            Color color = new Color(random.nextInt(), true);
            byte wanted = searched(color);
            assertEquals(wanted, MapPalette.matchColor(color), color.toString());
            assertEquals(wanted, MapPalette.matchColor(color), color.toString());
        }
    }
}
