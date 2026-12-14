package dev.magnetite.bridge.tile;

import org.jspecify.annotations.Nullable;

/** The Lidded methods, where a lid a plugin opened stays open until it closes it. */
final class LidCode implements TileCode {

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "open" -> {
                t.requirePlaced();
                t.act(TileAction.LID, 1, 0);
                return null;
            }
            case "close" -> {
                t.requirePlaced();
                t.act(TileAction.LID, 0, 0);
                return null;
            }
            case "isOpen" -> {
                return t.act(TileAction.LID_OPEN, 0, 0) != 0;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
