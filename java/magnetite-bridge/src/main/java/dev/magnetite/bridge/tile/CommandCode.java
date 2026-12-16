package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.inventory.MetaText;
import dev.magnetite.bridge.server.Text;
import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** The CommandBlock methods over the saved command. */
final class CommandCode implements TileCode {

    private static final String COMMAND = "Command";
    private static final String NAME = "CustomName";
    private static final String OUTPUT = "LastOutput";
    private static final String SUCCESS = "SuccessCount";
    private static final String DEFAULT_NAME = "@";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getCommand" -> {
                return t.text(COMMAND);
            }
            case "setCommand" -> {
                t.put(COMMAND, a[0] == null ? "" : a[0]);
                return null;
            }
            case "getName" -> {
                return Text.toLegacy(nameOf(t));
            }
            case "setName" -> {
                t.put(NAME, ComponentTags.toTag(MetaText.parse(a[0] == null ? DEFAULT_NAME : (String) a[0])));
                return null;
            }
            case "name" -> {
                if (a.length == 0) {
                    return nameOf(t);
                }
                t.put(NAME, a[0] == null ? DEFAULT_NAME : ComponentTags.toTag((Component) a[0]));
                return null;
            }
            case "lastOutput" -> {
                if (a.length == 0) {
                    return ComponentTags.fromTag(t.data().get(OUTPUT));
                }
                t.put(OUTPUT, a[0] == null ? null : ComponentTags.toTag((Component) a[0]));
                return null;
            }
            case "getSuccessCount" -> {
                return t.number(SUCCESS, 0);
            }
            case "setSuccessCount" -> {
                t.put(SUCCESS, a[0]);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static Component nameOf(TileAccess t) {
        Object saved = t.data().get(NAME);
        return saved == null ? Component.text(DEFAULT_NAME) : ComponentTags.fromTag(saved);
    }
}
