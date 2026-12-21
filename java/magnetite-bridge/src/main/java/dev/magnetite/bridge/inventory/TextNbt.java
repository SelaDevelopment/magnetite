package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import org.bukkit.inventory.ItemStack;

/** Text, click events and items as NBT values. */
public final class TextNbt {

    // Op 139 kind that parses NBT text.
    private static final int PARSE = 8;

    private TextNbt() {
    }

    /** A text component. */
    public static Object of(Component component) {
        return ComponentAdapters.textNbt(component);
    }

    /** Reads a text component. */
    public static Component read(Object nbt) {
        return ComponentAdapters.text(nbt);
    }

    /** Reads a click event from its fields. */
    public static ClickEvent<?> readClickEvent(Map<String, Object> fields) {
        Map<String, Object> text = Nbt.compound();
        text.put("text", "");
        text.put("click_event", fields);
        ClickEvent<?> event = read(text).clickEvent();
        if (event == null) {
            throw new IllegalArgumentException("Not a click event, " + fields);
        }
        return event;
    }

    /** Reads one item stack. */
    public static ItemStack readItem(Object nbt) {
        List<ItemStack> read = ComponentAdapters.stacks(List.of(nbt));
        if (read.isEmpty()) {
            throw new IllegalArgumentException("Not an item, " + nbt);
        }
        return read.getFirst();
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
