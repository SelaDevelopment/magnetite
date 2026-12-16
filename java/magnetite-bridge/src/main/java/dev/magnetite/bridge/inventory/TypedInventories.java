package dev.magnetite.bridge.inventory;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.Arrays;
import java.util.Iterator;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.BlastingRecipe;
import org.bukkit.inventory.CookingRecipe;
import org.bukkit.inventory.FurnaceRecipe;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Recipe;
import org.bukkit.inventory.RecipeChoice;
import org.bukkit.inventory.SmithingRecipe;
import org.bukkit.inventory.SmithingTransformRecipe;
import org.bukkit.inventory.SmithingTrimRecipe;
import org.bukkit.inventory.SmokingRecipe;
import org.bukkit.inventory.view.AnvilView;
import org.jspecify.annotations.Nullable;

/** Narrow inventory interfaces such as FurnaceInventory over a plain inventory. */
final class TypedInventories {

    private TypedInventories() {
    }

    /** The view a narrowed inventory answers view values from. */
    static final class Ref {
        volatile MenuViews.@Nullable Linked view;
    }

    private record Handler(Inventory base, Class<?> type, @Nullable InventoryHolder holder, Ref ref)
            implements InvocationHandler {

        @Override
        public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
            Object[] a = args == null ? new Object[0] : args;
            String name = method.getName();
            switch (name) {
                case "hashCode" -> {
                    if (a.length == 0) {
                        return System.identityHashCode(proxy);
                    }
                }
                case "equals" -> {
                    if (a.length == 1) {
                        return proxy == a[0] || base.equals(a[0]);
                    }
                }
                case "toString" -> {
                    if (a.length == 0) {
                        return type.getSimpleName() + "{" + base + "}";
                    }
                }
                case "getHolder" -> {
                    if (holder != null && a.length <= 1) {
                        return holder;
                    }
                }
                default -> {
                }
            }
            int slot = slot(name, a.length);
            if (slot >= 0) {
                if (name.startsWith("get")) {
                    return base.getItem(slot);
                }
                base.setItem(slot, (ItemStack) a[0]);
                return null;
            }
            if (special(name, a)) {
                return answer(name, a);
            }
            // The result slot of a crafter isn't part of its contents.
            if (base.getType() == InventoryType.CRAFTER && a.length == 0
                    && (name.equals("getContents") || name.equals("getStorageContents"))) {
                return Arrays.copyOf(base.getContents(), 9);
            }
            if (method.getDeclaringClass().isInstance(base)) {
                try {
                    return method.invoke(base, a);
                } catch (InvocationTargetException e) {
                    throw e.getCause();
                }
            }
            if (method.isDefault()) {
                return InvocationHandler.invokeDefault(proxy, method, a);
            }
            return fallback(method);
        }

        // The slot of a fixed slot accessor of this inventory type.
        private int slot(String name, int count) {
            boolean get = name.startsWith("get") && count == 0;
            boolean set = name.startsWith("set") && count == 1;
            if (!get && !set) {
                return -1;
            }
            String what = name.substring(3);
            InventoryType t = base.getType();
            return switch (t) {
                case FURNACE, BLAST_FURNACE, SMOKER -> switch (what) {
                    case "Smelting" -> 0;
                    case "Fuel" -> 1;
                    case "Result" -> 2;
                    default -> -1;
                };
                case BREWING -> switch (what) {
                    case "Ingredient" -> 3;
                    case "Fuel" -> 4;
                    default -> -1;
                };
                case BEACON, DECORATED_POT -> what.equals("Item") ? 0 : -1;
                case ENCHANTING -> switch (what) {
                    case "Item" -> 0;
                    case "Secondary" -> 1;
                    default -> -1;
                };
                case WORKBENCH, CRAFTING -> what.equals("Result") ? 0 : -1;
                case SMITHING -> what.equals("Result") ? 3 : -1;
                case JUKEBOX -> what.equals("Record") ? 0 : -1;
                default -> -1;
            };
        }

        private boolean special(String name, Object[] a) {
            return switch (name) {
                case "getMatrix", "setMatrix", "getRecipe", "isFuel", "canSmelt", "getRenameText",
                        "getRepairCostAmount", "setRepairCostAmount", "getRepairCost", "setRepairCost",
                        "getMaximumRepairCost", "setMaximumRepairCost", "getSelectedRecipeIndex",
                        "getSelectedRecipe", "getMerchant" -> a.length <= 1 && !(name.equals("getRecipe") && a.length == 1);
                default -> false;
            };
        }

        private @Nullable Object answer(String name, Object[] a) {
            MenuViews.Linked view = ref.view;
            switch (name) {
                case "getMatrix" -> {
                    ItemStack[] all = base.getContents();
                    ItemStack[] grid = Arrays.copyOfRange(all, 1, Math.min(all.length, 10));
                    for (int i = 0; i < grid.length; i++) {
                        grid[i] = grid[i] == null || grid[i].isEmpty() ? null : grid[i];
                    }
                    return grid;
                }
                case "setMatrix" -> {
                    ItemStack[] m = (ItemStack[]) a[0];
                    int cells = Math.min(9, base.getSize() - 1);
                    if (m.length > cells) {
                        throw new IllegalArgumentException("The grid has only " + cells + " slots");
                    }
                    for (int i = 0; i < cells; i++) {
                        base.setItem(i + 1, i < m.length ? m[i] : null);
                    }
                    return null;
                }
                case "getRecipe" -> {
                    return recipe(base);
                }
                case "isFuel" -> {
                    ItemStack s = (ItemStack) a[0];
                    return s != null && s.getType().isFuel();
                }
                case "canSmelt" -> {
                    return canSmelt((ItemStack) a[0], base.getType());
                }
                default -> {
                }
            }
            if (view instanceof AnvilView anvil) {
                switch (name) {
                    case "getRenameText" -> {
                        return anvil.getRenameText();
                    }
                    case "getRepairCostAmount" -> {
                        return anvil.getRepairItemCountCost();
                    }
                    case "setRepairCostAmount" -> {
                        anvil.setRepairItemCountCost((Integer) a[0]);
                        return null;
                    }
                    case "getRepairCost" -> {
                        return anvil.getRepairCost();
                    }
                    case "setRepairCost" -> {
                        anvil.setRepairCost((Integer) a[0]);
                        return null;
                    }
                    case "getMaximumRepairCost" -> {
                        return anvil.getMaximumRepairCost();
                    }
                    case "setMaximumRepairCost" -> {
                        anvil.setMaximumRepairCost((Integer) a[0]);
                        return null;
                    }
                    default -> {
                    }
                }
            }
            if (view instanceof MenuViews.Trading trading) {
                switch (name) {
                    case "getSelectedRecipeIndex" -> {
                        return trading.selected();
                    }
                    case "getSelectedRecipe" -> {
                        int i = trading.selected();
                        var recipes = trading.getMerchant().getRecipes();
                        return i >= 0 && i < recipes.size() ? recipes.get(i) : null;
                    }
                    case "getMerchant" -> {
                        return trading.getMerchant();
                    }
                    default -> {
                    }
                }
            }
            return name.startsWith("get") && !name.equals("getRenameText") ? 0 : null;
        }
    }

    // The recipe of the items in a crafting grid.
    private static @Nullable Recipe recipe(Inventory grid) {
        if (grid.getType() == InventoryType.SMITHING) {
            return smithing(grid);
        }
        ItemStack[] cells = new ItemStack[9];
        int wide = grid.getSize() > 5 ? 3 : 2;
        for (int i = 0; i < wide * wide; i++) {
            cells[i / wide * 3 + i % wide] = grid.getItem(i + 1);
        }
        List<World> worlds = Bukkit.getWorlds();
        return worlds.isEmpty() ? null : Bukkit.getCraftingRecipe(cells, worlds.getFirst());
    }

    // The smithing recipe that takes the three inputs.
    private static @Nullable Recipe smithing(Inventory table) {
        ItemStack result = table.getItem(3);
        if (result == null || result.isEmpty()) {
            return null;
        }
        Iterator<Recipe> it = Bukkit.recipeIterator();
        while (it.hasNext()) {
            if (it.next() instanceof SmithingRecipe r && takes(r.getBase(), table.getItem(1))
                    && takes(r.getAddition(), table.getItem(2)) && takes(template(r), table.getItem(0))) {
                return r;
            }
        }
        return null;
    }

    private static @Nullable RecipeChoice template(SmithingRecipe recipe) {
        return switch (recipe) {
            case SmithingTransformRecipe r -> r.getTemplate();
            case SmithingTrimRecipe r -> r.getTemplate();
            default -> null;
        };
    }

    // True when a choice takes an item. No choice takes only an empty slot.
    private static boolean takes(@Nullable RecipeChoice choice, @Nullable ItemStack item) {
        boolean empty = item == null || item.isEmpty();
        if (choice == null || choice == RecipeChoice.empty()) {
            return empty;
        }
        return !empty && choice.test(item);
    }

    // True when a cooking recipe of the furnace kind takes the item.
    private static boolean canSmelt(@Nullable ItemStack item, InventoryType type) {
        if (item == null || item.getType().isAir()) {
            return false;
        }
        Class<?> kind = switch (type) {
            case BLAST_FURNACE -> BlastingRecipe.class;
            case SMOKER -> SmokingRecipe.class;
            default -> FurnaceRecipe.class;
        };
        Iterator<Recipe> it = Bukkit.recipeIterator();
        while (it.hasNext()) {
            if (it.next() instanceof CookingRecipe<?> r && kind.isInstance(r) && r.getInputChoice().test(item)) {
                return true;
            }
        }
        return false;
    }

    private static @Nullable Object fallback(Method method) {
        Class<?> r = method.getReturnType();
        if (r == boolean.class) {
            return false;
        }
        if (r == int.class) {
            return 0;
        }
        if (r == float.class) {
            return 0f;
        }
        if (r == double.class) {
            return 0d;
        }
        if (r == long.class) {
            return 0L;
        }
        return null;
    }

    /** Narrows a plain inventory to a menu interface. */
    static Inventory narrow(Inventory base, Class<? extends Inventory> type, @Nullable InventoryHolder holder, Ref ref) {
        if (type == Inventory.class || type.isInstance(base)) {
            return base;
        }
        Object made = Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type},
                new Handler(base, type, holder, ref));
        return type.cast(made);
    }

    /** The plain inventory behind a narrowed one. */
    static Inventory base(Inventory inv) {
        if (Proxy.isProxyClass(inv.getClass()) && Proxy.getInvocationHandler(inv) instanceof Handler h) {
            return h.base();
        }
        return inv;
    }
}
