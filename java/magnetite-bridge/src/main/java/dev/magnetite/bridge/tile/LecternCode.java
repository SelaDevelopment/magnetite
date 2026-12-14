package dev.magnetite.bridge.tile;

import org.bukkit.inventory.meta.BookMeta;
import org.jspecify.annotations.Nullable;

/** The page a lectern is open at. */
final class LecternCode implements TileCode {

    private static final String PAGE = "Page";
    private static final String BOOK = "Book";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getPage" -> {
                return t.number(PAGE, 0);
            }
            case "setPage" -> {
                int pages = t.item(BOOK).getItemMeta() instanceof BookMeta book ? book.getPageCount() : 0;
                t.put(PAGE, Math.max(0, Math.min((Integer) a[0], pages - 1)));
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
