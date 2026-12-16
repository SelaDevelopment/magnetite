package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.MagnetiteInventory;
import dev.magnetite.bridge.inventory.MagnetiteInventoryView;
import dev.magnetite.bridge.inventory.MenuTop;
import dev.magnetite.bridge.inventory.MenuViews;
import dev.magnetite.bridge.inventory.PluginMenu;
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
import org.bukkit.inventory.CartographyInventory;
import org.bukkit.inventory.EnchantingInventory;
import org.bukkit.inventory.GrindstoneInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.LoomInventory;
import org.bukkit.inventory.MenuType;
import org.bukkit.inventory.SmithingInventory;
import org.bukkit.inventory.StonecutterInventory;
import org.bukkit.inventory.view.AnvilView;
import org.bukkit.inventory.view.EnchantmentView;
import org.jspecify.annotations.Nullable;

/** Proxy views and inventories of the menu events. */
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

    /** Builds a proxy of a menu interface. */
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

    /** Reads the items of a list of slots. */
    static byte[][] slots(Wire.Reader in) {
        int n = in.i32();
        byte[][] out = new byte[Math.max(n, 0)][];
        for (int i = 0; i < out.length; i++) {
            out[i] = in.bytes();
        }
        return out;
    }

    /** The view of the menu a player has open. */
    static InventoryView shown(MagnetitePlayer p, boolean plugin, int code, byte[][] own) {
        InventoryView open = p.shownView();
        Inventory openTop = MenuViews.base(open.getTopInventory());
        if (plugin && openTop instanceof MenuTop top && top.menu() != null) {
            top.menu().sync();
            return open;
        }
        // The typed view of the open menu.
        if (open instanceof MenuViews.Linked linked && linked.code() == code) {
            return linked;
        }
        if (code == 0) {
            return p.inventoryView();
        }
        if (MenuViews.menuNameOf(code) != null) {
            return MenuViews.world(p, code, Component.empty(), own, null);
        }
        // A menu Rust owns shows as a plain inventory with the contents it sent.
        InventoryType type = switch (code) {
            case 100 -> InventoryType.DISPENSER;
            case 101 -> InventoryType.HOPPER;
            case 102 -> InventoryType.SHULKER_BOX;
            case PluginMenu.JUKEBOX_CODE -> InventoryType.CHEST;
            default -> InventoryType.CHEST;
        };
        int size = own.length == 0 ? type.getDefaultSize() : own.length;
        MenuType menuType = code == PluginMenu.JUKEBOX_CODE ? MenuType.JUKEBOX : null;
        Inventory top = type == InventoryType.CHEST ? p.getServer().createInventory(null, Math.max(9, size - size % 9))
                : p.getServer().createInventory(null, type);
        for (int i = 0; i < own.length && i < top.getSize(); i++) {
            ItemStack stack = ItemCodec.decode(own[i]);
            if (stack != null) {
                top.setItem(i, stack);
            }
        }
        return new MagnetiteInventoryView(p, top, p.getInventory(), Component.empty(), menuType);
    }

    private static MagnetiteInventory plain(InventoryType type, ItemStack[] items) {
        MagnetiteInventory inv = MagnetiteInventory.menu(type, items.length);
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

    /** An anvil view over the two inputs and the result. */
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

    /** The view of a cartography table, loom or stonecutter over its inputs and the result. */
    static InventoryView station(HumanEntity player, int kind, ItemStack[] items) {
        InventoryType type = switch (kind) {
            case 3 -> InventoryType.CARTOGRAPHY;
            case 4 -> InventoryType.LOOM;
            default -> InventoryType.STONECUTTER;
        };
        MagnetiteInventory base = plain(type, items);
        int last = items.length - 1;
        Map<String, Function<Object[], @Nullable Object>> inv = new HashMap<>();
        inv.put("getInputItem/0", a -> base.getItem(0));
        inv.put("setInputItem/1", a -> {
            base.setItem(0, (ItemStack) a[0]);
            return null;
        });
        inv.put("getResult/0", a -> base.getItem(last));
        inv.put("setResult/1", a -> {
            base.setItem(last, (ItemStack) a[0]);
            return null;
        });
        Inventory top = switch (kind) {
            case 3 -> proxy(CartographyInventory.class, base, inv);
            case 4 -> proxy(LoomInventory.class, base, inv);
            default -> proxy(StonecutterInventory.class, base, inv);
        };
        return new MagnetiteInventoryView(player, top, player.getInventory(), type.defaultTitle());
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
