package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import java.util.HashMap;
import java.util.Map;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.Lightable;
import org.bukkit.inventory.CookingRecipe;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The Furnace methods over the saved times and the recipes players are owed experience for. */
final class FurnaceCode implements TileCode {

    private static final String BURN = "lit_time_remaining";
    private static final String COOK = "cooking_time_spent";
    private static final String TOTAL = "cooking_total_time";
    private static final String SPEED = "Paper.CookSpeedMultiplier";
    private static final String USED = "RecipesUsed";
    private static final double MOST_SPEED = 200;
    private static final int IDLE_TOTAL = 200;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getBurnTime" -> {
                return (short) t.number(BURN, 0);
            }
            case "setBurnTime" -> {
                short ticks = (Short) a[0];
                t.put(BURN, (int) ticks);
                // The block lights up or goes out with it.
                BlockData data = t.block();
                if (data instanceof Lightable lit) {
                    lit.setLit(ticks > 0);
                    t.block(data);
                }
                return null;
            }
            case "getCookTime" -> {
                return (short) t.number(COOK, 0);
            }
            case "setCookTime" -> {
                t.put(COOK, (int) (Short) a[0]);
                return null;
            }
            case "getCookTimeTotal" -> {
                return t.number(TOTAL, 0);
            }
            case "setCookTimeTotal" -> {
                t.put(TOTAL, a[0]);
                return null;
            }
            case "getCookSpeedMultiplier" -> {
                return t.number(SPEED, 1.0);
            }
            case "setCookSpeedMultiplier" -> {
                speed(t, (Double) a[0]);
                return null;
            }
            case "getRecipesUsed" -> {
                return used(t);
            }
            case "getRecipeUsedCount" -> {
                return count(t, key(a[0]));
            }
            case "hasRecipeUsedCount" -> {
                return t.peek(USED).containsKey(key(a[0]));
            }
            case "setRecipeUsedCount" -> {
                Preconditions.checkArgument(a[0] != null, "Furnace recipe cannot be null");
                setCount(t, ((CookingRecipe<?>) a[0]).getKey().toString(), (Integer) a[1]);
                return null;
            }
            case "setRecipesUsed" -> {
                Preconditions.checkArgument(a[0] != null, "Recipes used cannot be null");
                t.put(USED, null);
                ((Map<?, ?>) a[0]).forEach((recipe, n) ->
                        setCount(t, ((CookingRecipe<?>) recipe).getKey().toString(), n == null ? 0 : (Integer) n));
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    // A new speed also changes the time the item inside takes.
    private static void speed(TileAccess t, double speed) {
        Preconditions.checkArgument(speed >= 0, "Furnace speed multiplier cannot be negative");
        Preconditions.checkArgument(speed <= MOST_SPEED, "Furnace speed multiplier cannot more than 200");
        double before = t.number(SPEED, 1.0);
        int total = t.number(TOTAL, 0);
        t.put(SPEED, speed);
        Inventory inside = t.inventory(true);
        ItemStack item = inside == null ? null : inside.getItem(0);
        boolean cooks = item != null && !item.isEmpty() && total > 0 && before > 0;
        t.put(TOTAL, cooks ? (int) Math.ceil(total * before / speed) : IDLE_TOTAL);
    }

    private static String key(@Nullable Object recipe) {
        Preconditions.checkArgument(recipe != null, "Furnace recipe cannot be null");
        return ((NamespacedKey) recipe).toString();
    }

    private static int count(TileAccess t, String recipe) {
        return t.peek(USED).get(recipe) instanceof Number n ? n.intValue() : 0;
    }

    private static void setCount(TileAccess t, String recipe, int count) {
        if (count > 0) {
            t.child(USED).put(recipe, count);
        } else {
            t.child(USED).remove(recipe);
        }
    }

    private static Map<CookingRecipe<?>, Integer> used(TileAccess t) {
        Map<CookingRecipe<?>, Integer> out = new HashMap<>();
        for (String id : t.peek(USED).keySet()) {
            NamespacedKey key = NamespacedKey.fromString(id);
            if (key != null && Bukkit.getRecipe(key) instanceof CookingRecipe<?> recipe) {
                out.put(recipe, count(t, id));
            }
        }
        return out;
    }
}
