package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The items an entity wears. They are only decoded when somebody looks at them. */
final class WornItems {

    private byte @Nullable [][] sent;
    private @Nullable List<ItemStack> items;

    private WornItems(byte @Nullable [][] sent, @Nullable List<ItemStack> items) {
        this.sent = sent;
        this.items = items;
    }

    /** No slots at all. */
    static WornItems none() {
        return new WornItems(null, new ArrayList<>());
    }

    /** Takes the slots of an entity record. */
    static WornItems read(Wire.Reader in) {
        byte[][] sent = new byte[in.i32()][];
        for (int i = 0; i < sent.length; i++) {
            sent[i] = in.bytes();
        }
        return new WornItems(sent, null);
    }

    /** The items by slot. Changes stay in the record. */
    synchronized List<ItemStack> items() {
        List<ItemStack> known = items;
        if (known != null) {
            return known;
        }
        List<ItemStack> made = new ArrayList<>();
        for (byte[] item : sent == null ? new byte[0][] : sent) {
            ItemStack stack = ItemCodec.decode(item);
            made.add(stack == null ? ItemStack.empty() : stack);
        }
        items = made;
        sent = null;
        return made;
    }
}
