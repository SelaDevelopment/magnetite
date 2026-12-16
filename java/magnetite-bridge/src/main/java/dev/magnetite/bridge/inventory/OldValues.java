package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;
import org.jspecify.annotations.Nullable;

/** Reads plugin data that older configuration files hold as nested maps. */
final class OldValues {

    private static final Pattern INT = Pattern.compile("[-+]?(0|[1-9][0-9]*)i");
    private static final Pattern PLAIN_NUMBER = Pattern.compile("[-+]?[0-9.]+(e[-+]?[0-9]+)?");

    private OldValues() {
    }

    /** Returns the NBT of a value. */
    static @Nullable Object read(@Nullable Object value) {
        if (value instanceof Map<?, ?> map) {
            Map<String, Object> out = Nbt.compound();
            map.forEach((name, held) -> MetaComponents.put(out, name.toString(), read(held)));
            return out;
        }
        if (value instanceof List<?> list) {
            List<Object> out = new ArrayList<>();
            for (Object held : list) {
                Object nbt = read(held);
                if (nbt != null) {
                    out.add(nbt);
                }
            }
            return out;
        }
        return value instanceof String text ? text(text) : value;
    }

    private static Object text(String text) {
        if (INT.matcher(text).matches()) {
            return Integer.parseInt(text.substring(0, text.length() - 1));
        }
        // Numbers without a type letter were saved as text.
        if (PLAIN_NUMBER.matcher(text).matches()) {
            return text;
        }
        try {
            return ItemOps.parseSnbt(text);
        } catch (IllegalArgumentException e) {
            return text;
        }
    }
}
