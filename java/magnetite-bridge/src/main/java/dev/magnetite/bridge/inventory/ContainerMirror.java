package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import org.jspecify.annotations.Nullable;

/** One container of an online player, read and written through the inventory downcalls. */
record ContainerMirror(int player, int container) implements SlotStore.Mirror {

    @Override
    public byte @Nullable [][] read() {
        byte[] buffer = Native.inventoryRead(player, container);
        if (buffer == null) {
            return null;
        }
        Wire.Reader reader = new Wire.Reader(buffer);
        int count = reader.i32();
        if (count < 0 || count > 1024) {
            return null;
        }
        byte[][] out = new byte[count][];
        for (int i = 0; i < count; i++) {
            out[i] = reader.bytes();
        }
        return out;
    }

    @Override
    public void write(int slot, byte[] item) {
        Native.inventoryWrite(player, container, slot, item);
    }
}
