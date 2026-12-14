package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.inventory.TileInventories;
import java.util.Arrays;
import java.util.Objects;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The Campfire methods over its four saved items and their cooking times. */
final class CampfireCode implements TileCode {

    private static final int SIZE = 4;
    private static final String TIMES = "CookingTimes";
    private static final String TOTALS = "CookingTotalTimes";
    private static final String STOPPED = "Paper.StopCooking";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getSize" -> {
                return SIZE;
            }
            case "getItem" -> {
                return TileInventories.savedItem(t.data(), Objects.checkIndex((Integer) a[0], SIZE));
            }
            case "setItem" -> {
                TileInventories.savedItem(t.data(), Objects.checkIndex((Integer) a[0], SIZE), (ItemStack) a[1]);
                t.changed();
                return null;
            }
            case "getCookTime" -> {
                return t.four(TIMES)[(Integer) a[0]];
            }
            case "setCookTime" -> {
                set(t, TIMES, (Integer) a[0], (Integer) a[1]);
                return null;
            }
            case "getCookTimeTotal" -> {
                return t.four(TOTALS)[(Integer) a[0]];
            }
            case "setCookTimeTotal" -> {
                set(t, TOTALS, (Integer) a[0], (Integer) a[1]);
                return null;
            }
            case "stopCooking", "startCooking" -> {
                boolean stop = name.equals("stopCooking");
                if (a.length == 1) {
                    return stop(t, (Integer) a[0], stop);
                }
                for (int i = 0; i < SIZE; i++) {
                    stop(t, i, stop);
                }
                return null;
            }
            case "isCookingDisabled" -> {
                return stopped(t)[index((Integer) a[0])] != 0;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static void set(TileAccess t, String key, int index, int value) {
        int[] all = t.four(key);
        all[index] = value;
        t.put(key, all);
    }

    private static int index(int index) {
        Preconditions.checkArgument(index >= 0 && index < SIZE, "Slot index must be between 0 (incl) to 3 (incl)");
        return index;
    }

    private static byte[] stopped(TileAccess t) {
        return t.data().get(STOPPED) instanceof byte[] saved ? Arrays.copyOf(saved, SIZE) : new byte[SIZE];
    }

    // Stops or starts one slot and returns whether it was stopped before.
    private static boolean stop(TileAccess t, int slot, boolean stop) {
        byte[] all = stopped(t);
        boolean before = all[index(slot)] != 0;
        all[slot] = (byte) (stop ? 1 : 0);
        t.put(STOPPED, Arrays.equals(all, new byte[SIZE]) ? null : all);
        return before;
    }
}
