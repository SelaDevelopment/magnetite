package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Item changes through the item host call, each answered by the Rust item code. */
public final class ItemOps {

    private static final int DAMAGE = 1;
    private static final int ENCHANT = 2;
    private static final int TO_JSON = 3;
    private static final int FROM_JSON = 4;
    private static final int MODIFY = 5;
    private static final int CRAFT = 6;

    private ItemOps() {
    }

    private static HostCall.Result call(Wire.Writer w) {
        return HostCall.call(HostCall.ITEM, 0, w.toBytes());
    }

    private static @Nullable ItemStack decode(byte[] bytes) {
        MagnetiteItemStack s = ItemCodec.decode(bytes);
        return s;
    }

    /** Wears a stack like hurtAndBreak, unbreaking included. */
    public static ItemStack damage(ItemStack stack, int amount) {
        HostCall.Result r = call(new Wire.Writer().i32(DAMAGE).bytes(ItemCodec.encode(stack)).i32(amount));
        if (!r.ok()) {
            return stack.clone();
        }
        ItemStack out = decode(r.reader().bytes());
        return out == null ? ItemStack.empty() : out;
    }

    /** Enchants a stack like EnchantmentHelper enchantItem. */
    public static ItemStack enchant(ItemStack stack, int levels, boolean treasure, List<String> set, long seed) {
        Wire.Writer w = new Wire.Writer().i32(ENCHANT).bytes(ItemCodec.encode(stack)).i32(levels)
                .i32(treasure ? 1 : 0).i64(seed).i32(set.size());
        for (String key : set) {
            w.text(key);
        }
        HostCall.Result r = call(w);
        ItemStack out = r.ok() ? decode(r.reader().bytes()) : null;
        return out == null ? stack.clone() : out;
    }

    /** The JSON form of a stack, like ItemStack CODEC with JsonOps. */
    public static @Nullable String toJson(ItemStack stack) {
        HostCall.Result r = call(new Wire.Writer().i32(TO_JSON).bytes(ItemCodec.encode(stack)));
        return r.ok() ? r.reader().text() : null;
    }

    /** A stack from its JSON form. */
    public static @Nullable ItemStack fromJson(String json) {
        HostCall.Result r = call(new Wire.Writer().i32(FROM_JSON).text(json));
        return r.ok() ? decode(r.reader().bytes()) : null;
    }

    /** Applies a component argument onto a stack. */
    public static @Nullable ItemStack modify(ItemStack stack, String arguments) {
        HostCall.Result r = call(new Wire.Writer().i32(MODIFY).bytes(ItemCodec.encode(stack)).text(arguments));
        return r.ok() ? decode(r.reader().bytes()) : null;
    }

    /** The result of crafting a grid. */
    public record Crafted(String recipe, ItemStack result, List<ItemStack> remaining) {
    }

    /** Crafts a grid of four or nine cells like the crafting menus. */
    public static @Nullable Crafted craft(@Nullable ItemStack[] grid) {
        Wire.Writer w = new Wire.Writer().i32(CRAFT).i32(grid.length);
        for (ItemStack cell : grid) {
            w.bytes(ItemCodec.encode(cell));
        }
        HostCall.Result r = call(w);
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        String recipe = in.text();
        ItemStack result = decode(in.bytes());
        int n = in.i32();
        List<ItemStack> rest = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            ItemStack s = decode(in.bytes());
            rest.add(s == null ? ItemStack.empty() : s);
        }
        return new Crafted(recipe, result == null ? ItemStack.empty() : result, rest);
    }
}
