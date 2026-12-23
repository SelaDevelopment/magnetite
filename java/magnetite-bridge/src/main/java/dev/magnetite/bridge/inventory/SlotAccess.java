package dev.magnetite.bridge.inventory;

/** The slots of a container that lives somewhere else. */
public interface SlotAccess {

    /** Returns the slots as network items. */
    byte[][] read();

    /** Sets one slot. */
    void write(int slot, byte[] item);
}
