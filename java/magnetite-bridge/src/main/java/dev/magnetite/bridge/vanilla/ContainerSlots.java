package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.inventory.SlotAccess;
import net.minecraft.world.Container;

/** The slots of a Minecraft container for Bukkit. */
public record ContainerSlots(Container container) implements SlotAccess {

    @Override
    public byte[][] read() {
        byte[][] out = new byte[container.getContainerSize()][];
        for (int i = 0; i < out.length; i++) {
            out[i] = Items.bytes(container.getItem(i));
        }
        return out;
    }

    @Override
    public void write(int slot, byte[] item) {
        container.setItem(slot, Items.toMinecraft(item));
    }
}
