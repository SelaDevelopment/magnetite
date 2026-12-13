package dev.magnetite.bridge.server;

import dev.magnetite.bridge.inventory.MagnetiteInventory;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.CraftingInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Recipe;
import org.jspecify.annotations.Nullable;

/** A crafting grid for craft events, where slot 0 is the result like the menu in Rust. */
final class CraftingView implements InvocationHandler {

    private final Inventory inner;
    private final boolean small;

    private CraftingView(Inventory inner, boolean small) {
        this.inner = inner;
        this.small = small;
    }

    /** Builds the grid, small for the 2x2 player inventory grid. */
    static CraftingInventory of(boolean small, ItemStack result, ItemStack[] grid) {
        Inventory inner = new MagnetiteInventory(null, small ? InventoryType.CRAFTING : InventoryType.WORKBENCH,
                small ? 5 : 10, null);
        inner.setItem(0, result);
        for (int i = 0; i < grid.length && i + 1 < inner.getSize(); i++) {
            inner.setItem(i + 1, grid[i]);
        }
        return (CraftingInventory) Proxy.newProxyInstance(CraftingInventory.class.getClassLoader(),
                new Class<?>[] {CraftingInventory.class}, new CraftingView(inner, small));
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
                return (Recipe) null;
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
