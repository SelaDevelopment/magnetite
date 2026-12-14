package dev.magnetite.bridge.map;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.util.Random;
import org.junit.jupiter.api.Test;

/** Checks the rectangle of changed map pixels. */
class MapPatchTest {

    private static final int SIZE = MapPatch.SIZE;

    @Test
    void equalPicturesHaveNoPatch() {
        assertNull(MapPatch.between(new byte[SIZE * SIZE], new byte[SIZE * SIZE]));
    }

    @Test
    void onePixelIsOnePixel() {
        byte[] after = new byte[SIZE * SIZE];
        after[SIZE * SIZE - 1] = 5;
        MapPatch patch = MapPatch.between(new byte[SIZE * SIZE], after);
        assertNotNull(patch);
        assertEquals(SIZE - 1, patch.x());
        assertEquals(SIZE - 1, patch.y());
        assertEquals(1, patch.width());
        assertArrayEquals(new byte[] {5}, patch.colors());
    }

    @Test
    void drawingThePatchGivesTheNewPicture() {
        Random random = new Random(4);
        for (int round = 0; round < 200; round++) {
            byte[] before = new byte[SIZE * SIZE];
            random.nextBytes(before);
            byte[] after = before.clone();
            for (int i = random.nextInt(6); i >= 0; i--) {
                after[random.nextInt(after.length)] ^= 1;
            }
            MapPatch patch = MapPatch.between(before, after);
            if (patch != null) {
                assertEquals(0, patch.colors().length % patch.width());
                patch.draw(before);
            }
            assertArrayEquals(after, before);
        }
    }
}
