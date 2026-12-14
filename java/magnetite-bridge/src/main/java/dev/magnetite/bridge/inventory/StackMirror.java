package dev.magnetite.bridge.inventory;

/** A stack that shows an item kept elsewhere, such as a Minecraft stack. */
public interface StackMirror {

    /** Returns the item as it is now. */
    MagnetiteItemStack view();
}
