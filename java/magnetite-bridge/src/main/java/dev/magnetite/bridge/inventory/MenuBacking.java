package dev.magnetite.bridge.inventory;

import org.jspecify.annotations.Nullable;

/** A menu whose slots and rules a plugin keeps in Java, while Rust shows its window. */
public interface MenuBacking {

    /** The result of an anvil a plugin runs, its cost and whether the client gets everything again. */
    record Result(byte[] item, int cost, boolean resend) {
    }

    /** Returns the slots as network items. */
    byte[][] read();

    /** Sets one slot. */
    void write(int slot, byte[] item);

    /** Sends the menu to its player. */
    void open();

    /** Tells whether the plugin works out the anvil result itself. */
    boolean ownsResult();

    /** Works out the result for new inputs, null when the menu keeps the normal rules. */
    @Nullable Result prepare(byte[][] slots, @Nullable String rename);

    /** Sends what the plugin changed since the last tick. */
    void tick();

    /** Ends the menu after its window closed. */
    void closed();
}
