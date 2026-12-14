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
import java.util.Map;
import java.util.Set;
import java.util.logging.Level;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.event.HoverEvent;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.command.CommandSender;
import org.bukkit.configuration.InvalidConfigurationException;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.Player;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;

/** The Paper data component API behind mt components. */
@SuppressWarnings("deprecation")
final class ComponentChecks {

    private ComponentChecks() {
    }

    private static String plain(Component c) {
        return PlainTextComponentSerializer.plainText().serialize(c);
    }

    // A plain item given a name, lore and enchantments through its meta.
    private static ItemStack named() {
        ItemStack stack = ItemStack.of(Material.PAPER, 2);
        stack.editMeta(m -> {
            m.displayName(Component.text("Ticket", NamedTextColor.GOLD).append(Component.text(" one")));
            m.lore(List.of(Component.text("admits one")));
            m.addEnchant(Enchantment.UNBREAKING, 2, true);
            m.addEnchant(Enchantment.SHARPNESS, 1, true);
            m.getPersistentDataContainer().set(new NamespacedKey("magnetite", "seat"), PersistentDataType.INTEGER, 7);
        });
        return stack;
    }

    // Saving stacks as bytes and into configuration files, and what they are called.
    private static List<String> saving(Player p, ItemStack sword) throws InvalidConfigurationException {
        List<String> out = new ArrayList<>();
        ItemStack back = ItemStack.deserializeBytes(sword.serializeAsBytes());
        out.add("dc bytes " + back.equals(sword) + " " + plain(back.getData(DataComponentTypes.CUSTOM_NAME)));
        ItemStack[] many = ItemStack.deserializeItemsFromBytes(
                ItemStack.serializeItemsAsBytes(new ItemStack[] {sword, null, named()}));
        out.add("dc many " + many.length + " " + many[0].equals(sword) + " " + many[1].isEmpty() + " "
                + many[2].equals(named()));
        YamlConfiguration config = new YamlConfiguration();
        config.set("item", named());
        config.set("plain", ItemStack.of(Material.STONE, 5));
        String text = config.saveToString();
        YamlConfiguration loaded = new YamlConfiguration();
        loaded.loadFromString(text);
        out.add("dc yaml " + named().equals(loaded.getItemStack("item")) + " "
                + ItemStack.of(Material.STONE, 5).equals(loaded.getItemStack("plain")) + " "
                + text.contains("==: org.bukkit.inventory.ItemStack") + " " + text.contains("color:"));
        out.add("dc saved " + ((Map<?, ?>) sword.serialize().get("components")).get("minecraft:damage"));
        try {
            ItemStack.empty().serializeAsBytes();
            out.add("dc empty saved");
        } catch (IllegalArgumentException e) {
            out.add("dc empty refused");
        }
        Component shown = Component.text("dc hover").hoverEvent(named().asHoverEvent());
        p.sendMessage(shown);
        ItemStack hovered = Bukkit.getItemFactory().createItemStack("stone");
        if (shown.hoverEvent().value() instanceof HoverEvent.ShowItem item) {
            hovered = Bukkit.getUnsafe().deserializeItemHover(item);
        }
        out.add("dc hovered " + named().equals(hovered));
        out.add("dc names " + plain(sword.effectiveName()) + " "
                + ((TranslatableComponent) ItemStack.of(Material.STONE).effectiveName()).key());
        out.add("dc use " + ItemStack.of(Material.BOW).getMaxItemUseDuration(p) + " "
                + ItemStack.of(Material.APPLE).getMaxItemUseDuration(p) + " "
                + ItemStack.of(Material.GOAT_HORN).getMaxItemUseDuration(p) + " "
                + ItemStack.of(Material.STICK).getMaxItemUseDuration(p));
        return out;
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
            out.addAll(saving(p, sword));
            p.getInventory().setItem(0, sword);
            p.getInventory().setItem(1, named());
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
                // A stack from the server is the same item as one a plugin makes again.
                ItemStack mine = named();
                ItemStack theirs = p.getInventory().getItem(1);
                ItemStack other = named();
                other.editMeta(m -> m.displayName(Component.text("Other")));
                sender.sendMessage("dc similar " + mine.isSimilar(theirs) + " " + theirs.isSimilar(named()) + " "
                        + theirs.equals(mine) + " " + (theirs.hashCode() == named().hashCode()) + " "
                        + theirs.isSimilar(other) + " " + p.getInventory().containsAtLeast(named(), 2));
            } catch (Throwable t) {
                sender.sendMessage("dc failed " + t);
            }
            sender.sendMessage("dc done");
        }, 1);
    }
}
