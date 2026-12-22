package dev.magnetite.bridge.vanilla;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerRO;

/** Finds what a plugin changed in a section it replaced. */
final class SectionEdits {

    private static final int CELLS = LiveContainer.SIDE * LiveContainer.SIDE * LiveContainer.SIDE;
    private static final int WIDTH = 4;

    private SectionEdits() {
    }

    /** Turns a value into the number a record carries. */
    @FunctionalInterface
    interface Ids<T> {

        /** Returns the number of a value. */
        int of(T value);
    }

    /** Lists the position and value of each cell that differs from what the plugin saw. */
    static <T> int[] list(PalettedContainerRO<T> made, PalettedContainer<T> seen, BlockPos corner, Ids<T> ids) {
        int[] records = new int[CELLS * WIDTH];
        int n = 0;
        for (int i = 0; i < CELLS; i++) {
            int dx = i & 15;
            int dy = i >> 8;
            int dz = i >> 4 & 15;
            T value = made.get(dx, dy, dz);
            if (!value.equals(seen.get(dx, dy, dz))) {
                records[n++] = corner.getX() + dx;
                records[n++] = corner.getY() + dy;
                records[n++] = corner.getZ() + dz;
                records[n++] = ids.of(value);
            }
        }
        int[] out = new int[n];
        System.arraycopy(records, 0, out, 0, n);
        return out;
    }
}
