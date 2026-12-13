package dev.magnetite.bridge.server;

import dev.magnetite.bridge.inventory.MagnetiteInventory;
import dev.magnetite.bridge.inventory.MagnetiteInventoryView;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.HashMap;
import java.util.Map;
import java.util.function.Function;
import net.kyori.adventure.text.Component;
import org.bukkit.enchantments.EnchantmentOffer;
import org.bukkit.entity.HumanEntity;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.AnvilInventory;
import org.bukkit.inventory.EnchantingInventory;
import org.bukkit.inventory.GrindstoneInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.SmithingInventory;
import org.bukkit.inventory.view.AnvilView;
import org.bukkit.inventory.view.EnchantmentView;
import org.jspecify.annotations.Nullable;

/** Proxy views and inventories of the menu events, answered from the values Rust sent. */
final class MenuEventViews {

    private MenuEventViews() {
    }

    /** Anvil values a listener may read and change. */
    static final class AnvilState {
        @Nullable String rename;
        int repairCost;
        int repairItemCount;
        int maxRepairCost = 40;
        boolean bypassLimit;
    }

    /** Builds a proxy of a menu interface, answering from answers, then base, then default. */
    static <T> T proxy(Class<T> type, Object base, Map<String, Function<Object[], @Nullable Object>> answers) {
        Object made = Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, (self, method, args) -> {
            Object[] a = args == null ? new Object[0] : args;
            Function<Object[], @Nullable Object> answer = answers.get(method.getName() + "/" + a.length);
            if (answer != null) {
                return answer.apply(a);
            }
            switch (method.getName()) {
                case "hashCode" -> {
                    return System.identityHashCode(self);
                }
                case "equals" -> {
                    return self == a[0];
                }
                case "toString" -> {
                    return type.getSimpleName() + "{" + base + "}";
                }
                default -> {
                }
            }
            if (method.getDeclaringClass().isInstance(base)) {
                try {
                    return method.invoke(base, a);
                } catch (InvocationTargetException e) {
                    throw e.getCause();
                }
            }
            return fallback(method);
        });
        return type.cast(made);
    }

    private static @Nullable Object fallback(Method method) {
        Class<?> r = method.getReturnType();
        if (r == boolean.class) {
            return false;
        }
        if (r == int.class) {
            return 0;
        }
        if (r == long.class) {
            return 0L;
        }
        if (r == float.class) {
            return 0f;
        }
        if (r == double.class) {
            return 0d;
        }
        return null;
    }

    private static MagnetiteInventory plain(InventoryType type, ItemStack[] items) {
        MagnetiteInventory inv = new MagnetiteInventory(null, type, items.length);
        for (int i = 0; i < items.length; i++) {
            inv.setItem(i, items[i]);
        }
        return inv;
    }

    /** An enchanting table view with the item and lapis. */
    static EnchantmentView enchanting(HumanEntity player, ItemStack item, ItemStack lapis, int seed) {
        MagnetiteInventory base = plain(InventoryType.ENCHANTING, new ItemStack[] {item, lapis});
        Map<String, Function<Object[], @Nullable Object>> inv = new HashMap<>();
        inv.put("getItem/0", a -> base.getItem(0));
        inv.put("setItem/1", a -> {
            base.setItem(0, (ItemStack) a[0]);
            return null;
        });
        inv.put("getSecondary/0", a -> base.getItem(1));
        inv.put("setSecondary/1", a -> {
            base.setItem(1, (ItemStack) a[0]);
            return null;
        });
        EnchantingInventory top = proxy(EnchantingInventory.class, base, inv);
        InventoryView view = new MagnetiteInventoryView(player, top, player.getInventory(),
                Component.translatable("container.enchant"));
        int[] s = {seed};
        Map<String, Function<Object[], @Nullable Object>> v = new HashMap<>();
        v.put("getTopInventory/0", a -> top);
        v.put("getEnchantmentSeed/0", a -> s[0]);
        v.put("setEnchantmentSeed/1", a -> {
            s[0] = (Integer) a[0];
            return null;
        });
        v.put("getOffers/0", a -> new EnchantmentOffer[3]);
        return proxy(EnchantmentView.class, view, v);
    }

    /** An anvil view over the two inputs and the result, with the cost values in state. */
    static AnvilView anvil(HumanEntity player, ItemStack[] items, AnvilState state) {
        MagnetiteInventory base = plain(InventoryType.ANVIL, items);
        Map<String, Function<Object[], @Nullable Object>> inv = new HashMap<>();
        inv.put("getRenameText/0", a -> state.rename);
        inv.put("getRepairCostAmount/0", a -> state.repairItemCount);
        inv.put("setRepairCostAmount/1", a -> {
            state.repairItemCount = (Integer) a[0];
            return null;
        });
        inv.put("getRepairCost/0", a -> state.repairCost);
        inv.put("setRepairCost/1", a -> {
            state.repairCost = (Integer) a[0];
            return null;
        });
        inv.put("getMaximumRepairCost/0", a -> state.maxRepairCost);
        inv.put("setMaximumRepairCost/1", a -> {
            state.maxRepairCost = (Integer) a[0];
            return null;
        });
        inv.put("getFirstItem/0", a -> base.getItem(0));
        inv.put("setFirstItem/1", a -> {
            base.setItem(0, (ItemStack) a[0]);
            return null;
        });
        inv.put("getSecondItem/0", a -> base.getItem(1));
        inv.put("setSecondItem/1", a -> {
            base.setItem(1, (ItemStack) a[0]);
            return null;
        });
        inv.put("getResult/0", a -> base.getItem(2));
        inv.put("setResult/1", a -> {
            base.setItem(2, (ItemStack) a[0]);
            return null;
        });
        AnvilInventory top = proxy(AnvilInventory.class, base, inv);
        InventoryView view = new MagnetiteInventoryView(player, top, player.getInventory(),
                Component.translatable("container.repair"));
        Map<String, Function<Object[], @Nullable Object>> v = new HashMap<>(inv);
        v.put("getTopInventory/0", a -> top);
        v.put("setRepairItemCountCost/1", inv.get("setRepairCostAmount/1"));
        v.put("getRepairItemCountCost/0", inv.get("getRepairCostAmount/0"));
        v.put("bypassesEnchantmentLevelRestriction/0", a -> state.bypassLimit);
        v.put("bypassEnchantmentLevelRestriction/1", a -> {
            state.bypassLimit = (Boolean) a[0];
            return null;
        });
        return proxy(AnvilView.class, view, v);
    }

    /** A smithing table view over the template, base, addition and result. */
    static InventoryView smithing(HumanEntity player, ItemStack[] items) {
        MagnetiteInventory base = plain(InventoryType.SMITHING, items);
        Map<String, Function<Object[], @Nullable Object>> inv = new HashMap<>();
        inv.put("getResult/0", a -> base.getItem(3));
        inv.put("setResult/1", a -> {
            base.setItem(3, (ItemStack) a[0]);
            return null;
        });
        inv.put("getInputTemplate/0", a -> base.getItem(0));
        inv.put("getInputEquipment/0", a -> base.getItem(1));
        inv.put("getInputMineral/0", a -> base.getItem(2));
        SmithingInventory top = proxy(SmithingInventory.class, base, inv);
        return new MagnetiteInventoryView(player, top, player.getInventory(), Component.translatable("container.upgrade"));
    }

    /** A grindstone view over the two inputs and the result. */
    static InventoryView grindstone(HumanEntity player, ItemStack[] items) {
        MagnetiteInventory base = plain(InventoryType.GRINDSTONE, items);
        Map<String, Function<Object[], @Nullable Object>> inv = new HashMap<>();
        inv.put("getUpperItem/0", a -> base.getItem(0));
        inv.put("getLowerItem/0", a -> base.getItem(1));
        inv.put("getResult/0", a -> base.getItem(2));
        Inventory top = proxy(GrindstoneInventory.class, base, inv);
        return new MagnetiteInventoryView(player, top, player.getInventory(), Component.translatable("container.grindstone_title"));
    }
}
