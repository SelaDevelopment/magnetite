package dev.magnetite.bridge.tile;

import org.jspecify.annotations.Nullable;

/** The methods one block entity type adds to a block state. */
@FunctionalInterface
interface TileCode {

    /** Answers a method by its name, or returns the unhandled marker. */
    @Nullable Object call(TileAccess t, String name, Object[] a);
}
