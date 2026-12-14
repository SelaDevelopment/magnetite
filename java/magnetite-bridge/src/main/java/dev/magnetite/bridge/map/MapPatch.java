package dev.magnetite.bridge.map;

import java.util.Arrays;
import org.jspecify.annotations.Nullable;

/** The smallest rectangle that holds every changed pixel of a map. */
public record MapPatch(int x, int y, int width, byte[] colors) {

    /** Pixels on one side of a map. */
    public static final int SIZE = 128;

    /** Compares two pictures of a map, null when they are equal. */
    public static @Nullable MapPatch between(byte[] before, byte[] after) {
        int first = Arrays.mismatch(before, after);
        if (first < 0) {
            return null;
        }
        int top = first / SIZE;
        int bottom = top;
        int left = SIZE;
        int right = 0;
        for (int y = top; y < SIZE; y++) {
            int row = y * SIZE;
            int from = Arrays.mismatch(before, row, row + SIZE, after, row, row + SIZE);
            if (from < 0) {
                continue;
            }
            int to = SIZE - 1;
            while (to > from && before[row + to] == after[row + to]) {
                to--;
            }
            bottom = y;
            left = Math.min(left, from);
            right = Math.max(right, to);
        }
        if (left == SIZE) {
            return null;
        }
        int width = right - left + 1;
        byte[] colors = new byte[width * (bottom - top + 1)];
        for (int y = top; y <= bottom; y++) {
            System.arraycopy(after, y * SIZE + left, colors, (y - top) * width, width);
        }
        return new MapPatch(left, top, width, colors);
    }

    /** Draws the rectangle on a picture. */
    public void draw(byte[] picture) {
        for (int i = 0; i * width < colors.length; i++) {
            System.arraycopy(colors, i * width, picture, (y + i) * SIZE + x, width);
        }
    }
}
