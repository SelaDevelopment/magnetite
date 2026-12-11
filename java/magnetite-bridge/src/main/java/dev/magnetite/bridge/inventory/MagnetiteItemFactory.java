package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.base.AbstractItemFactory;
import java.util.Locale;
import java.util.function.UnaryOperator;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.HoverEvent;
import org.bukkit.Color;
import org.bukkit.Material;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.ItemMeta;
import org.jspecify.annotations.Nullable;

/** Item factory over Java side item stacks and meta. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteItemFactory extends AbstractItemFactory {

    /** The single instance. */
    public static final MagnetiteItemFactory INSTANCE = new MagnetiteItemFactory();

    private MagnetiteItemFactory() {
    }

    @Override
    public @Nullable ItemMeta getItemMeta(Material material) {
        if (material.isAir()) {
            return null;
        }
        return ItemMetaHandler.create(MagnetiteItemStack.metaTypeOf(material));
    }

    @Override
    public boolean isApplicable(@Nullable ItemMeta meta, @Nullable ItemStack stack) {
        return stack != null && isApplicable(meta, stack.getType());
    }

    @Override
    public boolean isApplicable(@Nullable ItemMeta meta, @Nullable Material material) {
        if (meta == null || material == null || material.isAir()) {
            return false;
        }
        ItemMetaHandler handler = ItemMetaHandler.of(meta);
        return handler == null || handler.metaType().isAssignableFrom(MagnetiteItemStack.metaTypeOf(material));
    }

    @Override
    public boolean equals(@Nullable ItemMeta meta1, @Nullable ItemMeta meta2) {
        if (meta1 == meta2) {
            return true;
        }
        if (meta1 == null || meta2 == null) {
            ItemMeta present = meta1 != null ? meta1 : meta2;
            ItemMetaHandler handler = ItemMetaHandler.of(present);
            return handler != null && handler.isEmpty();
        }
        return meta1.equals(meta2);
    }

    @Override
    public @Nullable ItemMeta asMetaFor(ItemMeta meta, ItemStack stack) {
        return asMetaFor(meta, stack.getType());
    }

    @Override
    public @Nullable ItemMeta asMetaFor(ItemMeta meta, Material material) {
        if (material.isAir()) {
            return null;
        }
        return ItemMetaHandler.copy(meta);
    }

    @Override
    public Color getDefaultLeatherColor() {
        return Color.fromRGB(0xA06540);
    }

    @Override
    public ItemStack createItemStack(String input) {
        String id = input.strip();
        int components = id.indexOf('[');
        if (components >= 0) {
            id = id.substring(0, components);
        }
        Material material = Material.matchMaterial(id.toLowerCase(Locale.ROOT));
        if (material == null || material.isLegacy()) {
            throw new IllegalArgumentException("Could not parse ItemStack: " + input);
        }
        MagnetiteItemStack plain = new MagnetiteItemStack(material, 1);
        if (components < 0) {
            return plain;
        }
        // Like ItemParser, the component argument patches the new stack.
        ItemStack parsed = ItemOps.modify(plain, input.strip().substring(components));
        if (parsed == null) {
            throw new IllegalArgumentException("Could not parse ItemStack: " + input);
        }
        return parsed;
    }

    @Override
    public ItemStack enchantItem(ItemStack item, int level, boolean allowTreasures) {
        return enchantWithLevels(item, level, allowTreasures, java.util.concurrent.ThreadLocalRandom.current());
    }

    @Override
    public ItemStack enchantItem(org.bukkit.World world, ItemStack item, int level, boolean allowTreasures) {
        return enchantItem(item, level, allowTreasures);
    }

    @Override
    public ItemStack enchantItem(org.bukkit.entity.Entity entity, ItemStack item, int level, boolean allowTreasures) {
        return enchantItem(item, level, allowTreasures);
    }

    @Override
    public ItemStack enchantWithLevels(ItemStack itemStack, int levels, boolean allowTreasure, java.util.Random random) {
        return ItemOps.enchant(itemStack, levels, allowTreasure, java.util.List.of(), random.nextLong());
    }

    @Override
    public ItemStack enchantWithLevels(ItemStack itemStack, int levels,
            io.papermc.paper.registry.set.RegistryKeySet<org.bukkit.enchantments.Enchantment> keySet,
            java.util.Random random) {
        java.util.List<String> names = new java.util.ArrayList<>();
        for (io.papermc.paper.registry.TypedKey<org.bukkit.enchantments.Enchantment> k : keySet.values()) {
            names.add(k.key().asString());
        }
        if (names.isEmpty()) {
            return itemStack.clone();
        }
        return ItemOps.enchant(itemStack, levels, false, names, random.nextLong());
    }

    @Override
    public net.md_5.bungee.api.chat.hover.content.Content hoverContentOf(ItemStack itemStack) {
        return new net.md_5.bungee.api.chat.hover.content.Item(itemStack.getType().getKey().toString(),
                itemStack.getAmount(), net.md_5.bungee.api.chat.ItemTag.ofNbt("{}"));
    }

    @Override
    public net.md_5.bungee.api.chat.hover.content.Content hoverContentOf(org.bukkit.entity.Entity entity) {
        return hoverContentOf(entity, (net.md_5.bungee.api.chat.BaseComponent) null);
    }

    @Override
    public net.md_5.bungee.api.chat.hover.content.Content hoverContentOf(org.bukkit.entity.Entity entity,
            @Nullable String customName) {
        return hoverContentOf(entity, customName == null ? null
                : net.md_5.bungee.api.chat.TextComponent.fromLegacy(customName));
    }

    @Override
    public net.md_5.bungee.api.chat.hover.content.Content hoverContentOf(org.bukkit.entity.Entity entity,
            net.md_5.bungee.api.chat.BaseComponent @Nullable [] customName) {
        return hoverContentOf(entity, customName == null || customName.length == 0 ? null
                : new net.md_5.bungee.api.chat.TextComponent(customName));
    }

    @Override
    public net.md_5.bungee.api.chat.hover.content.Content hoverContentOf(org.bukkit.entity.Entity entity,
            net.md_5.bungee.api.chat.@Nullable BaseComponent customName) {
        return new net.md_5.bungee.api.chat.hover.content.Entity(entity.getType().getKey().toString(),
                entity.getUniqueId().toString(), customName);
    }

    @Override
    public @Nullable Material getSpawnEgg(@Nullable EntityType type) {
        if (type == null || type == EntityType.UNKNOWN) {
            return null;
        }
        return Material.getMaterial(type.name() + "_SPAWN_EGG");
    }

    @Override
    public ItemStack ensureServerConversions(ItemStack item) {
        return item;
    }

    @Override
    public Component displayName(ItemStack itemStack) {
        return itemStack.effectiveName();
    }

    @Override
    public String getI18NDisplayName(@Nullable ItemStack item) {
        return item == null ? "" : item.getType().getKey().getKey();
    }

    @Override
    public HoverEvent<HoverEvent.ShowItem> asHoverEvent(ItemStack item, UnaryOperator<HoverEvent.ShowItem> op) {
        Key key = item.getType().getKey();
        return HoverEvent.showItem(op.apply(HoverEvent.ShowItem.showItem(key, item.getAmount())));
    }
}
