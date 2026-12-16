package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.nbt.Snbt;
import dev.magnetite.bridge.server.MagnetiteUnsafe;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.Material;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Item changes through the item host call. */
public final class ItemOps {

    private static final int DAMAGE = 1;
    private static final int ENCHANT = 2;
    private static final int TO_JSON = 3;
    private static final int FROM_JSON = 4;
    private static final int MODIFY = 5;
    private static final int CRAFT = 6;
    private static final int FROM_SAVED = 7;
    private static final int STACKS_TO_NBT = 13;
    private static final int NBT_TO_STACKS = 14;
    private static final int TO_SAVED = 15;
    private static final int USE_TICKS = 16;
    private static final int SNBT_TO_JSON = 18;
    private static final int TILE_OF_ITEM = 19;
    private static final int ITEM_OF_TILE = 20;
    private static final int PARSE_SNBT = 21;

    private ItemOps() {
    }

    private static HostCall.Result call(Wire.Writer w) {
        return HostCall.call(HostCall.ITEM, 0, w.toBytes());
    }

    private static @Nullable ItemStack decode(byte[] bytes) {
        MagnetiteItemStack s = ItemCodec.decode(bytes);
        return s;
    }

    /** Wears a stack. */
    public static ItemStack damage(ItemStack stack, int amount) {
        HostCall.Result r = call(new Wire.Writer().i32(DAMAGE).bytes(ItemCodec.encode(stack)).i32(amount));
        if (!r.ok()) {
            return stack.clone();
        }
        ItemStack out = decode(r.reader().bytes());
        return out == null ? ItemStack.empty() : out;
    }

    /** Enchants a stack. */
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

    /** The JSON form of a stack. */
    public static @Nullable String toJson(ItemStack stack) {
        HostCall.Result r = call(new Wire.Writer().i32(TO_JSON).bytes(ItemCodec.encode(stack)));
        return r.ok() ? r.reader().text() : null;
    }

    /** NBT text as JSON. */
    static String snbtToJson(String text) {
        HostCall.Result r = call(new Wire.Writer().i32(SNBT_TO_JSON).text(text));
        if (!r.ok()) {
            throw new IllegalArgumentException("Not NBT text, " + text);
        }
        return r.reader().text();
    }

    /** NBT text as a value. */
    public static Object parseSnbt(String text) {
        HostCall.Result r = call(new Wire.Writer().i32(PARSE_SNBT).text(text));
        if (!r.ok()) {
            throw new IllegalArgumentException("Not NBT text, " + text);
        }
        return Nbt.decode(r.reader().bytes());
    }

    /** What an item holds of a block entity. */
    record HeldTile(Map<String, Object> components, Map<String, Object> data) {
    }

    /** The saved fields of the block entity that components describe. */
    static byte[] tile(String kind, Map<String, Object> components) {
        Wire.Writer w = new Wire.Writer().i32(TILE_OF_ITEM).text(kind).i32(components.size());
        components.forEach((name, value) -> w.text(name).bytes(Nbt.encode(value)));
        HostCall.Result r = call(w);
        return r.ok() ? r.reader().bytes() : Nbt.encode(Nbt.compound());
    }

    /** The components an item needs to hold a block entity and the fields they leave out. */
    static HeldTile held(Material item, String kind, byte[] fields) {
        HostCall.Result r = call(new Wire.Writer().i32(ITEM_OF_TILE).text(item.getKey().toString()).text(kind)
                .bytes(fields));
        if (!r.ok()) {
            return new HeldTile(Nbt.compound(), Nbt.compound());
        }
        Wire.Reader in = r.reader();
        return new HeldTile(Nbt.decodeCompound(in.bytes()), Nbt.decodeCompound(in.bytes()));
    }

    /** A stack from its JSON form. */
    public static @Nullable ItemStack fromJson(String json) {
        HostCall.Result r = call(new Wire.Writer().i32(FROM_JSON).text(json));
        return r.ok() ? decode(r.reader().bytes()) : null;
    }

    /** A stack as a map for configuration files. */
    static Map<String, Object> toSaved(ItemStack stack) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("DataVersion", MagnetiteUnsafe.DATA_VERSION);
        if (stack.isEmpty()) {
            out.put("id", "minecraft:air");
        } else {
            HostCall.Result r = call(new Wire.Writer().i32(TO_SAVED).bytes(ItemCodec.encode(stack)));
            if (!r.ok()) {
                throw new IllegalStateException("Could not save " + stack.getType());
            }
            Wire.Reader in = r.reader();
            out.put("id", in.text());
            out.put("count", in.i32());
            Map<String, Object> components = new LinkedHashMap<>();
            for (int n = in.i32(); n > 0; n--) {
                components.put(in.text(), Snbt.compact(Nbt.decode(in.bytes())));
            }
            if (!components.isEmpty()) {
                out.put("components", components);
            }
        }
        out.put("schema_version", 1);
        return out;
    }

    /** A stack from its configuration map. */
    public static @Nullable ItemStack fromSaved(String id, int count, Map<?, ?> components) {
        Wire.Writer w = new Wire.Writer().i32(FROM_SAVED).text(id).i32(count).i32(components.size());
        for (Map.Entry<?, ?> e : components.entrySet()) {
            w.text(String.valueOf(e.getKey())).text(String.valueOf(e.getValue()));
        }
        HostCall.Result r = call(w);
        return r.ok() ? decode(r.reader().bytes()) : null;
    }

    /** The compressed NBT of a stack with its data version. */
    static byte[] toBytes(ItemStack stack) {
        if (stack.isEmpty()) {
            throw new IllegalArgumentException("Empty item cannot be serialized");
        }
        HostCall.Result r = call(new Wire.Writer().i32(STACKS_TO_NBT).i32(1).bytes(ItemCodec.encode(stack)));
        if (!r.ok()) {
            throw new IllegalStateException("Could not save " + stack.getType());
        }
        Wire.Reader in = r.reader();
        in.i32();
        Map<String, Object> tag = Nbt.decodeCompound(in.bytes());
        tag.put("DataVersion", MagnetiteUnsafe.DATA_VERSION);
        return Nbt.compress(tag);
    }

    /** A stack from its compressed NBT. */
    public static ItemStack fromBytes(byte[] data) {
        Map<String, Object> tag = Nbt.decompress(data);
        int version = tag.remove("DataVersion") instanceof Number n ? n.intValue() : 0;
        if (version > MagnetiteUnsafe.DATA_VERSION) {
            throw new IllegalArgumentException("The item was saved by a newer version, data version " + version);
        }
        if ("minecraft:air".equals(tag.getOrDefault("id", "minecraft:air"))) {
            return ItemStack.empty();
        }
        HostCall.Result r = call(new Wire.Writer().i32(NBT_TO_STACKS).i32(1).bytes(Nbt.encode(tag)));
        ItemStack out = null;
        if (r.ok()) {
            Wire.Reader in = r.reader();
            in.i32();
            out = decode(in.bytes());
        }
        if (out == null) {
            throw new IllegalArgumentException("Could not read the saved item " + tag.get("id"));
        }
        return out;
    }

    /** Ticks a stack can be used for. */
    static int useTicks(ItemStack stack) {
        HostCall.Result r = call(new Wire.Writer().i32(USE_TICKS).bytes(ItemCodec.encode(stack)));
        return r.ok() ? r.reader().i32() : 0;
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
