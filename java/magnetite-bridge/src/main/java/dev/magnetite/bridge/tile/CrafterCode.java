package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import java.util.stream.IntStream;
import org.jspecify.annotations.Nullable;

/** The Crafter methods over the saved slot switches and timers. */
final class CrafterCode implements TileCode {

    private static final String TICKS = "crafting_ticks_remaining";
    private static final String DISABLED = "disabled_slots";
    private static final String TRIGGERED = "triggered";
    private static final int SLOTS = 9;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getCraftingTicks" -> {
                return t.number(TICKS, 0);
            }
            case "setCraftingTicks" -> {
                t.put(TICKS, a[0]);
                return null;
            }
            case "isSlotDisabled" -> {
                int slot = slot((Integer) a[0]);
                return IntStream.of(disabled(t)).anyMatch(s -> s == slot);
            }
            case "setSlotDisabled" -> {
                int slot = slot((Integer) a[0]);
                IntStream rest = IntStream.of(disabled(t)).filter(s -> s != slot);
                boolean disable = (Boolean) a[1];
                t.put(DISABLED, (disable ? IntStream.concat(rest, IntStream.of(slot)) : rest).sorted().toArray());
                return null;
            }
            case "isTriggered" -> {
                return t.flag(TRIGGERED, false);
            }
            case "setTriggered" -> {
                t.put(TRIGGERED, (Boolean) a[0] ? 1 : 0);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static int slot(int slot) {
        Preconditions.checkArgument(slot >= 0 && slot < SLOTS, "Invalid slot index %s for Crafter", slot);
        return slot;
    }

    private static int[] disabled(TileAccess t) {
        return t.data().get(DISABLED) instanceof int[] saved ? saved : new int[0];
    }
}
