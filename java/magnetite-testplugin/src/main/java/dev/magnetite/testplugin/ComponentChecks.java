package dev.magnetite.testplugin;

import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.datacomponent.DataComponentTypes;
import io.papermc.paper.datacomponent.item.BundleContents;
import io.papermc.paper.datacomponent.item.Equippable;
import io.papermc.paper.datacomponent.item.FoodProperties;
import io.papermc.paper.datacomponent.item.ItemLore;
import io.papermc.paper.datacomponent.item.Tool;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.logging.Level;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.plugin.java.JavaPlugin;

/** The Paper data component API behind mt components. */
final class ComponentChecks {

    private ComponentChecks() {
    }

    private static String plain(Component c) {
        return PlainTextComponentSerializer.plainText().serialize(c);
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("dc needs a player");
            return;
        }
        List<String> out = new ArrayList<>();
        try {
            ItemStack sword = ItemStack.of(Material.DIAMOND_SWORD);
            out.add("dc default " + sword.getData(DataComponentTypes.MAX_DAMAGE) + " "
                    + sword.hasData(DataComponentTypes.TOOL) + " " + sword.isDataOverridden(DataComponentTypes.TOOL));
            out.add("dc repair " + sword.isRepairableBy(ItemStack.of(Material.DIAMOND)) + " "
                    + sword.isRepairableBy(ItemStack.of(Material.STICK)));
            sword.setData(DataComponentTypes.DAMAGE, 10);
            sword.setData(DataComponentTypes.CUSTOM_NAME, Component.text("Edge"));
            sword.setData(DataComponentTypes.LORE, ItemLore.lore(List.of(Component.text("sharp"))));
            sword.setData(DataComponentTypes.UNBREAKABLE);
            sword.unsetData(DataComponentTypes.TOOL);
            out.add("dc set " + sword.getData(DataComponentTypes.DAMAGE) + " "
                    + plain(sword.getData(DataComponentTypes.CUSTOM_NAME)) + " "
                    + sword.hasData(DataComponentTypes.UNBREAKABLE) + " " + sword.hasData(DataComponentTypes.TOOL) + " "
                    + sword.isDataOverridden(DataComponentTypes.TOOL));
            // The meta sees what the components hold.
            ItemMeta meta = sword.getItemMeta();
            out.add("dc meta " + plain(meta.displayName()) + " " + meta.isUnbreakable());
            sword.resetData(DataComponentTypes.TOOL);
            out.add("dc reset " + sword.hasData(DataComponentTypes.TOOL) + " "
                    + sword.isDataOverridden(DataComponentTypes.TOOL));
            ItemStack other = ItemStack.of(Material.DIAMOND_SWORD);
            other.copyDataFrom(sword, t -> t.equals(DataComponentTypes.CUSTOM_NAME));
            out.add("dc copy " + plain(other.getData(DataComponentTypes.CUSTOM_NAME)) + " "
                    + other.isDataOverridden(DataComponentTypes.DAMAGE));
            Set<DataComponentType> skip = Set.of(DataComponentTypes.DAMAGE, DataComponentTypes.LORE,
                    DataComponentTypes.UNBREAKABLE);
            out.add("dc matches " + sword.matchesWithoutData(other, skip) + " "
                    + sword.matchesWithoutData(other, Set.of()));
            // A value equal to the item default only clears the patch entry.
            other.setData(DataComponentTypes.DAMAGE, 3);
            other.setData(DataComponentTypes.DAMAGE, 0);
            out.add("dc default again " + other.isDataOverridden(DataComponentTypes.DAMAGE));
            ItemStack apple = ItemStack.of(Material.APPLE);
            FoodProperties food = apple.getData(DataComponentTypes.FOOD);
            apple.setData(DataComponentTypes.FOOD, food.toBuilder().nutrition(9).build());
            apple.setData(DataComponentTypes.MAX_STACK_SIZE, 16);
            out.add("dc food " + food.nutrition() + " " + apple.getData(DataComponentTypes.FOOD).nutrition() + " "
                    + apple.getMaxStackSize());
            ItemType type = ItemType.APPLE;
            out.add("dc type " + type.getDefaultData(DataComponentTypes.FOOD).nutrition() + " "
                    + type.hasDefaultData(DataComponentTypes.CONSUMABLE) + " "
                    + type.getDefaultDataTypes().contains(DataComponentTypes.MAX_STACK_SIZE));
            ItemStack stick = ItemStack.of(Material.STICK);
            stick.setData(DataComponentTypes.EQUIPPABLE, Equippable.equippable(EquipmentSlot.HEAD).build());
            stick.setData(DataComponentTypes.TOOL, Tool.tool().defaultMiningSpeed(4).build());
            stick.setData(DataComponentTypes.ITEM_MODEL, Key.key("magnetite", "wand"));
            out.add("dc stick " + stick.getData(DataComponentTypes.EQUIPPABLE).slot() + " "
                    + stick.getData(DataComponentTypes.TOOL).defaultMiningSpeed() + " "
                    + stick.getData(DataComponentTypes.ITEM_MODEL).asString());
            ItemStack bundle = ItemStack.of(Material.BUNDLE);
            bundle.setData(DataComponentTypes.BUNDLE_CONTENTS, BundleContents.bundleContents(List.of(sword.clone())));
            ItemStack inside = bundle.getData(DataComponentTypes.BUNDLE_CONTENTS).contents().getFirst();
            out.add("dc bundle " + plain(inside.getData(DataComponentTypes.CUSTOM_NAME)) + " "
                    + inside.getData(DataComponentTypes.DAMAGE));
            out.add("dc player " + p.hasData(DataComponentTypes.CUSTOM_NAME) + " "
                    + p.getDataOrDefault(DataComponentTypes.CUSTOM_NAME, Component.text("none")).equals(
                            Component.text("none")));
            p.getInventory().setItem(0, sword);
        } catch (Throwable t) {
            out.add("dc failed " + t);
            plugin.getLogger().log(Level.WARNING, "component checks failed", t);
        }
        for (String line : out) {
            sender.sendMessage(line);
        }
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            try {
                ItemStack held = p.getInventory().getItem(0);
                sender.sendMessage("dc held " + held.getData(DataComponentTypes.DAMAGE) + " "
                        + plain(held.getData(DataComponentTypes.CUSTOM_NAME)) + " "
                        + held.hasData(DataComponentTypes.UNBREAKABLE));
            } catch (Throwable t) {
                sender.sendMessage("dc failed " + t);
            }
            sender.sendMessage("dc done");
        }, 1);
    }
}
