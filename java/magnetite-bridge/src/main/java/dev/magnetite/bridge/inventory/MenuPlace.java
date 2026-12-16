package dev.magnetite.bridge.inventory;

/** The block or entity whose own menu shows a container. */
record MenuPlace(int world, int x, int y, int z, boolean half, int entity) {

    /** A container block. */
    static MenuPlace block(int world, int x, int y, int z, boolean half) {
        return new MenuPlace(world, x, y, z, half, -1);
    }

    /** A container entity. */
    static MenuPlace entity(int id) {
        return new MenuPlace(0, 0, 0, 0, false, id);
    }
}
