package dev.magnetite.bridge.server;

import dev.magnetite.bridge.inventory.MagnetiteInventory;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.entity.Player;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.CraftingInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Recipe;
import org.jspecify.annotations.Nullable;

/** A crafting grid for craft events. */
final class CraftingView implements InvocationHandler {

    private final Player player;
    private final Inventory inner;
    private final boolean small;
    private final @Nullable Recipe recipe;

    private CraftingView(Player player, Inventory inner, boolean small, @Nullable Recipe recipe) {
        this.player = player;
        this.inner = inner;
        this.small = small;
        this.recipe = recipe;
    }

    /** Builds the grid of a player. */
    static CraftingInventory of(Player player, boolean small, ItemStack result, ItemStack[] grid,
            @Nullable Recipe recipe) {
        Inventory inner = new MagnetiteInventory(player, small ? InventoryType.CRAFTING : InventoryType.WORKBENCH,
                small ? 5 : 10, null);
        inner.setItem(0, result);
        for (int i = 0; i < grid.length && i + 1 < inner.getSize(); i++) {
            inner.setItem(i + 1, grid[i]);
        }
        return (CraftingInventory) Proxy.newProxyInstance(CraftingInventory.class.getClassLoader(),
                new Class<?>[] {CraftingInventory.class}, new CraftingView(player, inner, small, recipe));
    }

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        switch (method.getName()) {
            case "getResult" -> {
                return inner.getItem(0);
            }
            case "setResult" -> {
                inner.setItem(0, (ItemStack) args[0]);
                return null;
            }
            case "getMatrix" -> {
                int n = small ? 4 : 9;
                ItemStack[] out = new ItemStack[n];
                for (int i = 0; i < n; i++) {
                    out[i] = inner.getItem(i + 1);
                }
                return out;
            }
            case "setMatrix" -> {
                ItemStack[] grid = (ItemStack[]) args[0];
                for (int i = 0; i < grid.length; i++) {
                    inner.setItem(i + 1, grid[i]);
                }
                return null;
            }
            case "getRecipe" -> {
                return recipe;
            }
            case "getViewers" -> {
                return new ArrayList<>(List.of(player));
            }
            case "hashCode" -> {
                return System.identityHashCode(proxy);
            }
            case "equals" -> {
                return proxy == args[0];
            }
            case "toString" -> {
                return "CraftingView{" + inner + "}";
            }
            default -> {
                try {
                    return method.invoke(inner, args);
                } catch (InvocationTargetException e) {
                    throw e.getCause();
                }
            }
        }
    }
}
