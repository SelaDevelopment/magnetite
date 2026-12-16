package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.inventory.MetaText;
import dev.magnetite.bridge.server.Text;
import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** The Nameable methods over the saved custom name. */
final class NameCode implements TileCode {

    private static final String NAME = "CustomName";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "customName" -> {
                if (a.length == 0) {
                    return t.data().get(NAME) == null ? null : ComponentTags.fromTag(t.data().get(NAME));
                }
                t.put(NAME, a[0] == null ? null : ComponentTags.toTag((Component) a[0]));
                return null;
            }
            case "getCustomName" -> {
                Object saved = t.data().get(NAME);
                return saved == null ? null : Text.toLegacy(ComponentTags.fromTag(saved));
            }
            case "setCustomName" -> {
                t.put(NAME, a[0] == null ? null : ComponentTags.toTag(MetaText.parse((String) a[0])));
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
