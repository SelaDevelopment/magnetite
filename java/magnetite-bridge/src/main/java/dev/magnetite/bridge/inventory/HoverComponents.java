package dev.magnetite.bridge.inventory;

import com.google.gson.JsonParser;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.nbt.api.BinaryTagHolder;
import net.kyori.adventure.text.event.DataComponentValue;
import net.kyori.adventure.text.event.DataComponentValueConverterRegistry;
import net.kyori.adventure.text.serializer.gson.GsonDataComponentValue;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The item components inside hover events, readable as JSON and as NBT text. */
public final class HoverComponents implements DataComponentValueConverterRegistry.Provider {

    private static final Key ID = Key.key("magnetite", "components");

    @Override
    public Key id() {
        return ID;
    }

    @Override
    public Iterable<DataComponentValueConverterRegistry.Conversion<?, ?>> conversions() {
        return List.of(DataComponentValueConverterRegistry.Conversion.convert(
                DataComponentValue.TagSerializable.class, GsonDataComponentValue.class, (key, value) ->
                        GsonDataComponentValue.gsonDataComponentValue(
                                JsonParser.parseString(ItemOps.snbtToJson(value.asBinaryTag().string())))));
    }

    /** Returns the components a stack changes from its item, a removed one marked as such. */
    static Map<Key, DataComponentValue> of(ItemStack stack) {
        Map<Key, DataComponentValue> out = new LinkedHashMap<>();
        if (ItemOps.toSaved(stack).get("components") instanceof Map<?, ?> components) {
            components.forEach((key, text) -> {
                String name = String.valueOf(key);
                if (name.startsWith("!")) {
                    out.put(Key.key(name.substring(1)), DataComponentValue.removed());
                } else {
                    out.put(Key.key(name), BinaryTagHolder.binaryTagHolder(String.valueOf(text)));
                }
            });
        }
        return out;
    }

    /** Returns a component value as NBT text, or null for a kind nobody can read. */
    public static @Nullable String text(DataComponentValue value) {
        return switch (value) {
            case DataComponentValue.Removed ignored -> "{}";
            case DataComponentValue.TagSerializable tag -> tag.asBinaryTag().string();
            // JSON text reads as NBT text.
            case GsonDataComponentValue gson -> gson.element().toString();
            default -> null;
        };
    }
}
