package dev.magnetite.bridge.vanilla;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.NbtIo;

/** Converts NBT between Minecraft and the nameless form Rust speaks. */
final class Tags {

    private Tags() {
    }

    static CompoundTag read(byte[] bytes) {
        try {
            DataInputStream in = new DataInputStream(new ByteArrayInputStream(bytes));
            return bytes.length > 0 && NbtIo.readAnyTag(in, NbtAccounter.unlimitedHeap()) instanceof CompoundTag tag
                    ? tag : new CompoundTag();
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    static byte[] write(CompoundTag tag) {
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            NbtIo.writeAnyTag(tag, new DataOutputStream(out));
            return out.toByteArray();
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }
}
