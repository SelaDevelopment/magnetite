package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import org.bukkit.inventory.ItemStack;

/** Text, click events and items as NBT values, for records that hold them. */
public final class TextNbt {

    // Op 139 kind that parses NBT text.
    private static final int PARSE = 8;

    private TextNbt() {
    }

    /** A text component, as a string when it is plain. */
    public static Object of(Component component) {
        return ComponentAdapters.textNbt(component);
    }

    /** The fields of a click event with its action. */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> clickEvent(ClickEvent<?> event) {
        Object text = ComponentAdapters.textNbt(Component.text("").clickEvent(event));
        return text instanceof Map<?, ?> m && m.get("click_event") instanceof Map<?, ?> click
                ? (Map<String, Object>) click : Nbt.compound();
    }

    /** One item stack. */
    public static Object item(ItemStack stack) {
        return ComponentAdapters.stacksNbt(List.of(stack)).getFirst();
    }

    /** A compound from its text form. */
    public static Map<String, Object> parse(String text) {
        HostCall.Result r = HostCall.call(HostCall.ENTITY_STATE, 0,
                new Wire.Writer().i32(PARSE).i32(-1).text(text).toBytes());
        if (!r.ok()) {
            throw new IllegalArgumentException("Not an NBT compound, " + text);
        }
        return Nbt.decodeCompound(r.reader().bytes());
    }
}
