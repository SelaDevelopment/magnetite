package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import org.jspecify.annotations.Nullable;

/** The BrewingStand methods over the saved times and the fuel. */
final class BrewingCode implements TileCode {

    private static final String TIME = "BrewTime";
    private static final String TOTAL = "total_brew_time";
    private static final String FUEL = "Fuel";
    private static final int VANILLA_TOTAL = 400;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getBrewingTime" -> {
                return t.number(TIME, 0);
            }
            case "setBrewingTime" -> {
                t.put(TIME, a[0]);
                return null;
            }
            case "getRecipeBrewTime" -> {
                return t.number(TOTAL, VANILLA_TOTAL);
            }
            case "setRecipeBrewTime" -> {
                Preconditions.checkArgument((Integer) a[0] > 0, "recipeBrewTime must be positive");
                t.put(TOTAL, a[0]);
                return null;
            }
            case "getFuelLevel" -> {
                return t.number(FUEL, 0);
            }
            case "setFuelLevel" -> {
                t.put(FUEL, a[0]);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
