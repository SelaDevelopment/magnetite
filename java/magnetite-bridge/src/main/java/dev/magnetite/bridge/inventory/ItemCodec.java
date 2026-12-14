package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.registry.GameData;
import java.io.ByteArrayOutputStream;
import java.util.Arrays;
import org.bukkit.Material;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Vanilla network item codec bytes. */
public final class ItemCodec {

    private static final byte[] EMPTY = new byte[0];

    private ItemCodec() {
    }

    /** Decodes one slot. */
    public static @Nullable MagnetiteItemStack decode(byte[] bytes) {
        if (bytes.length == 0) {
            return null;
        }
        int[] pos = {0};
        int count = readVarInt(bytes, pos);
        if (count <= 0) {
            return null;
        }
        int tail = pos[0];
        Material material = GameData.get().itemMaterial(readVarInt(bytes, pos));
        if (material == null || material.isAir()) {
            return null;
        }
        MagnetiteItemStack stack = new MagnetiteItemStack(material, count);
        stack.wire(Arrays.copyOfRange(bytes, tail, bytes.length), pos[0] - tail);
        return stack;
    }

    /** Encodes one slot. */
    public static byte[] encode(@Nullable ItemStack given) {
        if (given == null || given.getType().isAir() || given.getAmount() <= 0) {
            return EMPTY;
        }
        ItemStack stack = unwrap(given);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        writeVarInt(out, stack.getAmount());
        if (stack instanceof MagnetiteItemStack changed && changed.metaDirty()) {
            int id = GameData.get().itemId(stack.getType());
            ByteArrayOutputStream plain = new ByteArrayOutputStream();
            writeVarInt(plain, stack.getAmount());
            writeVarInt(plain, Math.max(id, 0));
            writeVarInt(plain, 0);
            writeVarInt(plain, 0);
            byte[] applied = changed.encodeWithMeta(plain.toByteArray());
            if (applied != null) {
                return applied;
            }
        }
        if (!(stack instanceof MagnetiteItemStack) && stack.hasItemMeta()) {
            ItemMetaHandler handler = ItemMetaHandler.of(stack.getItemMeta());
            int id = GameData.get().itemId(stack.getType());
            if (handler != null && id >= 0 && HostCall.available()) {
                ByteArrayOutputStream plain = new ByteArrayOutputStream();
                writeVarInt(plain, stack.getAmount());
                writeVarInt(plain, id);
                writeVarInt(plain, 0);
                writeVarInt(plain, 0);
                HostCall.Result r = HostCall.call(
                        HostCall.ITEM_META_SET, 0,
                        new Wire.Writer().bytes(plain.toByteArray()).raw(handler.toRecord())
                                .toBytes());
                if (r.ok()) {
                    return r.reader().bytes();
                }
            }
        }
        byte[] tail = stack instanceof MagnetiteItemStack magnetite ? magnetite.wireTail() : null;
        if (tail != null) {
            out.write(tail, 0, tail.length);
            return out.toByteArray();
        }
        int id = GameData.get().itemId(stack.getType());
        if (id < 0) {
            return EMPTY;
        }
        writeVarInt(out, id);
        writeVarInt(out, 0);
        writeVarInt(out, 0);
        return out.toByteArray();
    }

    /** Finds the Magnetite stack behind a paper-api ItemStack, whose clone is its delegate. */
    static ItemStack unwrap(ItemStack stack) {
        if (stack instanceof StackMirror mirror) {
            return mirror.view();
        }
        if (stack instanceof MagnetiteItemStack || stack.getClass() != ItemStack.class) {
            return stack;
        }
        ItemStack delegate = stack.clone();
        return delegate instanceof MagnetiteItemStack ? delegate : stack;
    }

    static int readVarInt(byte[] bytes, int[] pos) {
        int value = 0;
        for (int shift = 0; shift < 35; shift += 7) {
            if (pos[0] >= bytes.length) {
                return -1;
            }
            byte b = bytes[pos[0]++];
            value |= (b & 0x7F) << shift;
            if ((b & 0x80) == 0) {
                return value;
            }
        }
        return -1;
    }

    private static void writeVarInt(ByteArrayOutputStream out, int value) {
        int rest = value;
        while ((rest & ~0x7F) != 0) {
            out.write((rest & 0x7F) | 0x80);
            rest >>>= 7;
        }
        out.write(rest);
    }
}
