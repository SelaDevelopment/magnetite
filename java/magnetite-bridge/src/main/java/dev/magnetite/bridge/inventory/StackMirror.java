package dev.magnetite.bridge.inventory;

/** A stack that shows an item kept elsewhere. */
public interface StackMirror {

    /** Returns the item as it is now. */
    MagnetiteItemStack view();
}
