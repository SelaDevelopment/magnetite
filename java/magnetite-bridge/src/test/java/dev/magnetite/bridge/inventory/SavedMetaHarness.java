package dev.magnetite.bridge.inventory;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.OldNames;
import java.io.IOException;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import net.kyori.adventure.text.Component;
import org.bukkit.Color;
import org.bukkit.FireworkEffect;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.configuration.InvalidConfigurationException;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.configuration.serialization.ConfigurationSerialization;
import org.bukkit.craftbukkit.inventory.SerializableMeta;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.inventory.ItemFlag;
import org.bukkit.inventory.meta.BookMeta;
import org.bukkit.inventory.meta.Damageable;
import org.bukkit.inventory.meta.FireworkEffectMeta;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.inventory.meta.MapMeta;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.persistence.PersistentDataType;

/** Item metas in configuration files. */
@SuppressWarnings("deprecation")
public final class SavedMetaHarness {

    private static final NamespacedKey LEVEL = new NamespacedKey("demo", "level");

    private SavedMetaHarness() {
    }

    /** Runs the checks. */
    public static void run() throws Exception {
        register();
        commonSettingsSurvive();
        everyFireworkShapeSurvives();
        kindsKeepTheirOwnSettings();
        theOrderOfHiddenLinesDoesNotMatter();
        oldConfigurationsStillLoad();
        oldNamesLeadToKeys();
        pluginDataTravelsAsBytes();
    }

    private static void register() {
        ConfigurationSerialization.registerClass(SerializableMeta.class, "ItemMeta");
        MetaViews.register();
    }

    private static ItemMeta saved(ItemMeta meta) throws InvalidConfigurationException {
        YamlConfiguration out = new YamlConfiguration();
        out.set("meta", meta);
        YamlConfiguration in = new YamlConfiguration();
        in.loadFromString(out.saveToString());
        return assertInstanceOf(ItemMeta.class, in.get("meta"));
    }

    private static void commonSettingsSurvive() throws InvalidConfigurationException {
        ItemMeta meta = ItemMetaHandler.create(Material.DIAMOND_SWORD);
        meta.setDisplayName("§cRed");
        meta.lore(List.of(Component.text("one"), Component.translatable("block.minecraft.stone")));
        meta.addEnchant(Enchantment.SHARPNESS, 4, true);
        meta.addItemFlags(ItemFlag.HIDE_ENCHANTS, ItemFlag.HIDE_UNBREAKABLE);
        meta.setUnbreakable(true);
        ((Damageable) meta).setDamage(7);
        ItemMeta back = saved(meta);
        assertEquals(meta, back);
        assertEquals(meta.hashCode(), back.hashCode());
        assertEquals("UNSPECIFIC", meta.serialize().get("meta-type"));
        assertFalse(meta.serialize().containsKey("unhandled"));
        meta.getPersistentDataContainer().set(LEVEL, PersistentDataType.INTEGER, 12);
        assertEquals("{\n    \"demo:level\": 12\n}", meta.serialize().get("PublicBukkitValues"));
    }

    private static void everyFireworkShapeSurvives() throws InvalidConfigurationException {
        for (FireworkEffect.Type type : FireworkEffect.Type.values()) {
            FireworkEffectMeta meta = assertInstanceOf(FireworkEffectMeta.class,
                    ItemMetaHandler.create(Material.FIREWORK_STAR));
            meta.setEffect(FireworkEffect.builder().with(type).withColor(Color.RED).build());
            FireworkEffect effect = assertInstanceOf(FireworkEffectMeta.class, saved(meta)).getEffect();
            assertEquals(meta.getEffect(), effect);
            assertEquals(type, effect == null ? null : effect.getType());
        }
    }

    private static void kindsKeepTheirOwnSettings() throws InvalidConfigurationException {
        BookMeta book = assertInstanceOf(BookMeta.class, ItemMetaHandler.create(Material.WRITTEN_BOOK));
        book.setTitle("Title");
        book.setAuthor("Author");
        book.addPage("first", "second");
        assertEquals(book, saved(book));
        assertEquals("BOOK_SIGNED", book.serialize().get("meta-type"));
        MapMeta map = assertInstanceOf(MapMeta.class, ItemMetaHandler.create(Material.FILLED_MAP));
        map.setScaling(true);
        assertTrue(assertInstanceOf(MapMeta.class, saved(map)).isScaling());
    }

    private static void theOrderOfHiddenLinesDoesNotMatter() {
        ItemMeta one = ItemMetaHandler.create(Material.STONE);
        one.addItemFlags(ItemFlag.HIDE_DYE);
        one.addItemFlags(ItemFlag.HIDE_UNBREAKABLE);
        ItemMeta other = ItemMetaHandler.create(Material.STONE);
        other.addItemFlags(ItemFlag.HIDE_UNBREAKABLE);
        other.addItemFlags(ItemFlag.HIDE_DYE);
        assertEquals(one, other);
        assertEquals(one.hashCode(), other.hashCode());
    }

    private static void oldConfigurationsStillLoad() {
        ItemMeta meta = SavedMeta.read(Map.of("meta-type", "UNSPECIFIC", "display-name", "Plain name",
                "enchants", Map.of("DAMAGE_ALL", 3), "ItemFlags", List.of("HIDE_POTION_EFFECTS")));
        assertEquals(Component.text("Plain name"), meta.displayName());
        assertEquals(3, meta.getEnchantLevel(Enchantment.SHARPNESS));
        assertTrue(meta.hasItemFlag(ItemFlag.HIDE_ADDITIONAL_TOOLTIP));
        assertThrows(NoSuchElementException.class, () -> SavedMeta.read(Map.of("display-name", "x")));
        assertThrows(IllegalArgumentException.class, () -> SavedMeta.read(Map.of("meta-type", "NOPE")));
    }

    private static void oldNamesLeadToKeys() {
        assertEquals("minecraft:sharpness", NamespacedKey.fromString(OldNames.enchantment("DAMAGE_ALL")).toString());
        assertEquals("minecraft:armor", NamespacedKey.fromString(OldNames.attribute("GENERIC_ARMOR")).toString());
    }

    private static void pluginDataTravelsAsBytes() throws IOException {
        PersistentDataContainer data = new MagnetitePersistentDataContainer();
        data.set(LEVEL, PersistentDataType.STRING, "high");
        MagnetitePersistentDataContainer back = new MagnetitePersistentDataContainer();
        back.readFromBytes(data.serializeToBytes());
        assertEquals(data, back);
        assertArrayEquals(data.serializeToBytes(), back.serializeToBytes());
        assertThrows(IllegalArgumentException.class, () -> back.get(LEVEL, PersistentDataType.INTEGER));
    }
}
