package dev.magnetite.api.tile;

/** Tile coordinates within one world. */
public record TilePos(int x, int z) {

    /** Number of checkerboard colors. */
    public static final int COLORS = 4;

    /** Returns a tile checkerboard color. Bit 0 is the X parity and bit 1 the Z parity. */
    public static int color(int x, int z) {
        return (x & 1) | ((z & 1) << 1);
    }

    /** Returns the tile containing a chunk. */
    public static TilePos ofChunk(int chunkX, int chunkZ, int tileSize) {
        checkSize(tileSize);
        return new TilePos(Math.floorDiv(chunkX, tileSize), Math.floorDiv(chunkZ, tileSize));
    }

    /** Returns the tile containing a block column. */
    public static TilePos ofBlock(int blockX, int blockZ, int tileSize) {
        return ofChunk(blockX >> 4, blockZ >> 4, tileSize);
    }

    /** Unpacks a position made by toLong. */
    public static TilePos fromLong(long packed) {
        return new TilePos((int) packed, (int) (packed >>> 32));
    }

    /** Returns this tile's checkerboard color. */
    public int color() {
        return color(x, z);
    }

    /** Packs this position into a long with X in the low 32 bits and Z in the high 32 bits. */
    public long toLong() {
        return (x & 0xFFFFFFFFL) | ((long) z << 32);
    }

    /** Returns the lowest chunk X this tile owns, halo excluded. */
    public int minChunkX(int tileSize) {
        checkSize(tileSize);
        return x * tileSize;
    }

    /** Returns the lowest chunk Z this tile owns, halo excluded. */
    public int minChunkZ(int tileSize) {
        checkSize(tileSize);
        return z * tileSize;
    }

    /** Tells whether this tile owns a chunk, halo excluded. */
    public boolean ownsChunk(int chunkX, int chunkZ, int tileSize) {
        return equals(ofChunk(chunkX, chunkZ, tileSize));
    }

    private static void checkSize(int tileSize) {
        if (tileSize < 1) {
            throw new IllegalArgumentException("tileSize must be at least 1: " + tileSize);
        }
    }
}
