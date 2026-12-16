package dev.magnetite.bridge.inventory;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.Wire;
import java.util.List;
import java.util.Set;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.Style;
import net.kyori.adventure.text.format.TextDecoration;
import org.bukkit.Color;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemFlag;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.meta.Damageable;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.inventory.meta.components.CustomModelDataComponent;
import org.bukkit.inventory.meta.components.EquippableComponent;
import org.bukkit.inventory.meta.components.FoodComponent;
import org.bukkit.inventory.meta.components.JukeboxPlayableComponent;
import org.bukkit.inventory.meta.components.ToolComponent;
import org.bukkit.inventory.meta.components.UseCooldownComponent;
import org.junit.jupiter.api.Test;

/** Item meta settings and the record they cross to Rust in. */
@SuppressWarnings({"deprecation", "removal"})
class ItemMetaTest {

    private static ItemMeta empty() {
        return ItemMetaHandler.create(null);
    }

    private static ItemMeta crossed(ItemMeta meta) {
        ItemMetaHandler handler = ItemMetaHandler.of(meta);
        assertNotNull(handler);
        return ItemMetaHandler.fromRecord(null, new Wire.Reader(handler.toRecord()));
    }

    @Test
    void everyNameMethodSharesOneName() {
        ItemMeta meta = empty();
        assertEquals("", meta.getDisplayName());
        assertEquals("", meta.getItemName());
        assertFalse(meta.hasDisplayName());
        meta.setDisplayName("\u00a7aGreen");
        assertTrue(meta.hasDisplayName() && meta.hasCustomName());
        Style green = Style.style(NamedTextColor.GREEN).decorations(Set.of(TextDecoration.values()), false);
        assertEquals(Component.empty().append(Component.text("Green", green)), meta.customName());
        ItemMeta back = crossed(meta);
        assertEquals("\u00a7aGreen", back.getDisplayName());
        assertEquals(meta, back);
        meta.customName(Component.text("Plain"));
        assertEquals("Plain", meta.getDisplayName());
        assertEquals("Plain", meta.getDisplayNameComponent()[0].toPlainText());
        meta.setDisplayName(null);
        assertFalse(meta.hasCustomName());
    }

    @Test
    void componentGettersNeverReturnNothing() {
        ItemMeta meta = empty();
        assertTrue(meta.getCustomModelDataComponent().getFloats().isEmpty());
        assertEquals(0, meta.getFood().getNutrition());
        assertEquals(1F, meta.getUseCooldown().getCooldownSeconds());
        assertTrue(meta.getTool().getRules().isEmpty());
        assertEquals(EquipmentSlot.HEAD, meta.getEquippable().getSlot());
        assertNotNull(meta.getJukeboxPlayable().getSongKey());
        assertFalse(meta.hasCustomModelDataComponent() || meta.hasFood() || meta.hasUseCooldown() || meta.hasTool()
                || meta.hasEquippable() || meta.hasJukeboxPlayable());
        assertThrows(IllegalStateException.class, meta::getMaxStackSize);
        assertNull(meta.getItemModel());
    }

    @Test
    void simpleSettingsCross() {
        ItemMeta meta = empty();
        meta.setItemModel(new NamespacedKey("demo", "crown"));
        meta.setTooltipStyle(new NamespacedKey("demo", "gold"));
        meta.setEnchantmentGlintOverride(false);
        meta.setMaxStackSize(16);
        meta.setRarity(ItemRarity.EPIC);
        meta.setEnchantable(7);
        meta.setGlider(true);
        meta.setFireResistant(true);
        ((Damageable) meta).setMaxDamage(40);
        ((Damageable) meta).setDamage(3);
        ItemMeta back = crossed(meta);
        assertEquals(meta, back);
        assertEquals("demo:crown", String.valueOf(back.getItemModel()));
        assertEquals("demo:gold", String.valueOf(back.getTooltipStyle()));
        assertTrue(back.hasEnchantmentGlintOverride());
        assertFalse(back.getEnchantmentGlintOverride());
        assertEquals(16, back.getMaxStackSize());
        assertEquals(ItemRarity.EPIC, back.getRarity());
        assertEquals(7, back.getEnchantable());
        assertTrue(back.isGlider() && back.isFireResistant());
        assertEquals(40, ((Damageable) back).getMaxDamage());
        ((Damageable) back).resetDamage();
        assertFalse(((Damageable) back).hasDamageValue());
        back.setMaxStackSize(null);
        assertFalse(back.hasMaxStackSize());
        assertThrows(IllegalArgumentException.class, () -> back.setMaxStackSize(100));
    }

    @Test
    void customModelDataKeepsEveryPart() {
        ItemMeta meta = empty();
        CustomModelDataComponent data = meta.getCustomModelDataComponent();
        data.setFloats(List.of(2.5F, 4F));
        data.setFlags(List.of(true, false));
        data.setStrings(List.of("ruby"));
        data.setColors(List.of(Color.fromRGB(0x102030)));
        assertFalse(meta.hasCustomModelData());
        meta.setCustomModelDataComponent(data);
        data.setFloats(List.of());
        ItemMeta back = crossed(meta);
        CustomModelDataComponent read = back.getCustomModelDataComponent();
        assertEquals(List.of(2.5F, 4F), read.getFloats());
        assertEquals(List.of(true, false), read.getFlags());
        assertEquals(List.of("ruby"), read.getStrings());
        assertEquals(List.of(Color.fromRGB(0x102030)), read.getColors());
        assertEquals(2, back.getCustomModelData());
        back.setCustomModelData(9);
        assertEquals(List.of(9F), back.getCustomModelDataComponent().getFloats());
        back.setCustomModelData(null);
        assertFalse(back.hasCustomModelData());
    }

    @Test
    void foodCooldownAndSongCross() {
        ItemMeta meta = empty();
        FoodComponent food = meta.getFood();
        food.setNutrition(4);
        food.setSaturation(2.4F);
        food.setCanAlwaysEat(true);
        meta.setFood(food);
        UseCooldownComponent cooldown = meta.getUseCooldown();
        cooldown.setCooldownSeconds(2.5F);
        cooldown.setCooldownGroup(new NamespacedKey("demo", "spells"));
        meta.setUseCooldown(cooldown);
        JukeboxPlayableComponent song = meta.getJukeboxPlayable();
        song.setSongKey(NamespacedKey.minecraft("cat"));
        meta.setJukeboxPlayable(song);
        ItemMeta back = crossed(meta);
        assertEquals(food, back.getFood());
        assertTrue(back.getFood().canAlwaysEat());
        assertEquals(cooldown, back.getUseCooldown());
        assertEquals("demo:spells", String.valueOf(back.getUseCooldown().getCooldownGroup()));
        assertEquals("minecraft:cat", back.getJukeboxPlayable().getSongKey().toString());
        assertThrows(IllegalArgumentException.class, () -> food.setNutrition(-1));
    }

    @Test
    void toolRulesEditTheirTool() {
        ItemMeta meta = empty();
        ToolComponent tool = meta.getTool();
        tool.setDefaultMiningSpeed(1.5F);
        tool.setDamagePerBlock(2);
        ToolComponent.ToolRule rule = tool.addRule(Material.STONE, 6F, true);
        tool.addRule(List.of(Material.DIRT, Material.SAND), null, null);
        rule.setSpeed(8F);
        meta.setTool(tool);
        ToolComponent back = crossed(meta).getTool();
        assertEquals(1.5F, back.getDefaultMiningSpeed());
        assertEquals(2, back.getDamagePerBlock());
        assertEquals(2, back.getRules().size());
        ToolComponent.ToolRule first = back.getRules().getFirst();
        assertEquals(8F, first.getSpeed());
        assertEquals(true, first.isCorrectForDrops());
        assertEquals(Set.of(Material.STONE), Set.copyOf(first.getBlocks()));
        ToolComponent.ToolRule second = back.getRules().getLast();
        assertNull(second.getSpeed());
        assertNull(second.isCorrectForDrops());
        assertEquals(Set.of(Material.DIRT, Material.SAND), Set.copyOf(second.getBlocks()));
        assertTrue(back.removeRule(first));
        assertEquals(1, back.getRules().size());
    }

    @Test
    void equippableCrosses() {
        ItemMeta meta = empty();
        EquippableComponent worn = meta.getEquippable();
        worn.setSlot(EquipmentSlot.CHEST);
        worn.setModel(new NamespacedKey("demo", "robe"));
        worn.setEquipSound(Sound.ITEM_ARMOR_EQUIP_GOLD);
        worn.setAllowedEntities(List.of(EntityType.PLAYER, EntityType.ZOMBIE));
        worn.setSwappable(false);
        meta.setEquippable(worn);
        EquippableComponent back = crossed(meta).getEquippable();
        assertEquals(EquipmentSlot.CHEST, back.getSlot());
        assertEquals("demo:robe", String.valueOf(back.getModel()));
        assertEquals(Sound.ITEM_ARMOR_EQUIP_GOLD, back.getEquipSound());
        assertEquals(Set.of(EntityType.PLAYER, EntityType.ZOMBIE), Set.copyOf(back.getAllowedEntities()));
        assertFalse(back.isSwappable());
        assertTrue(back.isDispensable());
        assertNull(empty().getEquippable().getAllowedEntities());
    }

    @Test
    void itemFlagsShareTheTooltipWithOtherSettings() {
        ItemMeta meta = empty();
        meta.setHideTooltip(true);
        meta.addItemFlags(ItemFlag.values());
        ItemMeta back = crossed(meta);
        assertEquals(Set.of(ItemFlag.values()), back.getItemFlags());
        assertTrue(back.isHideTooltip());
        back.removeItemFlags(ItemFlag.HIDE_ADDITIONAL_TOOLTIP, ItemFlag.HIDE_DYE);
        assertFalse(back.hasItemFlag(ItemFlag.HIDE_ADDITIONAL_TOOLTIP));
        assertTrue(back.hasItemFlag(ItemFlag.HIDE_ENCHANTS));
        back.removeItemFlags(ItemFlag.values());
        back.setHideTooltip(false);
        assertEquals(empty(), back);
    }

    @Test
    void adventureBlocksCross() {
        ItemMeta meta = empty();
        meta.setDestroyableKeys(List.of(NamespacedKey.minecraft("stone"), NamespacedKey.minecraft("dirt")));
        ItemMeta back = crossed(meta);
        assertTrue(back.hasDestroyableKeys());
        assertFalse(back.hasPlaceableKeys());
        assertEquals(Set.of(NamespacedKey.minecraft("stone"), NamespacedKey.minecraft("dirt")),
                back.getDestroyableKeys());
    }
}
