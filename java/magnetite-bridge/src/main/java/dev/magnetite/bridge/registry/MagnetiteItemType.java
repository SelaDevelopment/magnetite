package dev.magnetite.bridge.registry;

import com.google.common.collect.ImmutableMultimap;
import com.google.common.collect.Multimap;
import dev.magnetite.bridge.base.AbstractItemType;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import java.util.List;
import java.util.Set;
import java.util.function.Consumer;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.block.BlockType;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.ItemMeta;
import org.jspecify.annotations.Nullable;

/** Item registry entry, with stack size and durability from Rust and name rules as fallback. */
@SuppressWarnings({"deprecation", "removal", "unchecked"})
final class MagnetiteItemType extends AbstractItemType implements ItemType.Typed<ItemMeta> {

    private static final List<String> SINGLE = List.of("_SWORD", "_PICKAXE", "_AXE", "_SHOVEL", "_HOE",
            "_HELMET", "_CHESTPLATE", "_LEGGINGS", "_BOOTS", "_BOAT", "_RAFT", "_MINECART", "_HORSE_ARMOR",
            "_SHULKER_BOX", "_BUNDLE", "_STEW", "_SOUP", "_BUCKET", "_SPEAR");
    private static final Set<String> SINGLE_NAMES = Set.of("BOW", "CROSSBOW", "TRIDENT", "MACE", "SHIELD", "ELYTRA",
            "FISHING_ROD", "CARROT_ON_A_STICK", "WARPED_FUNGUS_ON_A_STICK", "SHEARS", "FLINT_AND_STEEL", "BRUSH",
            "SPYGLASS", "DEBUG_STICK", "KNOWLEDGE_BOOK", "BUNDLE", "GOAT_HORN", "SADDLE", "MINECART", "CAKE",
            "TOTEM_OF_UNDYING", "ENCHANTED_BOOK", "WRITABLE_BOOK", "POTION", "SPLASH_POTION", "LINGERING_POTION",
            "SHULKER_BOX", "WOLF_ARMOR", "TURTLE_HELMET");
    private static final List<String> SIXTEEN = List.of("_SIGN", "_HANGING_SIGN", "_BANNER", "_EGG");
    private static final Set<String> SIXTEEN_NAMES = Set.of("ENDER_PEARL", "SNOWBALL", "EGG", "BUCKET",
            "HONEY_BOTTLE", "ARMOR_STAND", "WRITTEN_BOOK", "WIND_CHARGE");

    private final NamespacedKey key;
    private final Class<? extends ItemMeta> metaClass;

    MagnetiteItemType(NamespacedKey key) {
        this.key = key;
        Class<?> declared = ApiConstants.typeArgument(ItemType.class, KeyedProxy.enumName(key));
        this.metaClass = declared != null && ItemMeta.class.isAssignableFrom(declared)
                ? declared.asSubclass(ItemMeta.class) : ItemMeta.class;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public String translationKey() {
        return (hasBlockType() ? "block." : "item.") + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public String getTranslationKey() {
        return translationKey();
    }

    @Override
    public Typed<ItemMeta> typed() {
        return this;
    }

    @Override
    public <M extends ItemMeta> Typed<M> typed(Class<M> itemMetaType) {
        return (Typed<M>) (Typed<?>) this;
    }

    @Override
    public Class<ItemMeta> getItemMetaClass() {
        return (Class<ItemMeta>) metaClass;
    }

    @Override
    public ItemStack createItemStack() {
        return createItemStack(1);
    }

    @Override
    public ItemStack createItemStack(int amount) {
        return new MagnetiteItemStack(asMaterial(), amount);
    }

    @Override
    public ItemStack createItemStack(Consumer<? super ItemMeta> metaConfigurator) {
        return createItemStack(1, metaConfigurator);
    }

    @Override
    public ItemStack createItemStack(int amount, Consumer<? super ItemMeta> metaConfigurator) {
        ItemStack stack = createItemStack(amount);
        ItemMeta meta = stack.getItemMeta();
        metaConfigurator.accept(meta);
        stack.setItemMeta(meta);
        return stack;
    }

    @Override
    public Material asMaterial() {
        Material material = Material.getMaterial(KeyedProxy.enumName(key));
        if (material == null) {
            throw new IllegalStateException("No material for item " + key);
        }
        return material;
    }

    @Override
    public boolean hasBlockType() {
        return Registry.BLOCK.get(key) != null;
    }

    @Override
    public BlockType getBlockType() {
        BlockType block = Registry.BLOCK.get(key);
        if (block == null) {
            throw new IllegalStateException(key + " has no block");
        }
        return block;
    }

    @Override
    public int getMaxStackSize() {
        int known = GameData.get().maxStackSize(key);
        if (known > 0) {
            return known;
        }
        String name = KeyedProxy.enumName(key);
        if (SINGLE_NAMES.contains(name) || name.startsWith("MUSIC_DISC_") || endsWithAny(name, SINGLE)) {
            return 1;
        }
        if (SIXTEEN_NAMES.contains(name) || endsWithAny(name, SIXTEEN)) {
            return 16;
        }
        return 64;
    }

    @Override
    public short getMaxDurability() {
        return (short) Math.max(0, GameData.get().maxDamage(key));
    }

    private static boolean endsWithAny(String name, List<String> suffixes) {
        for (String suffix : suffixes) {
            if (name.endsWith(suffix)) {
                return true;
            }
        }
        return false;
    }

    /** Default component facts of the item, read once from the Rust item data. */
    private record Facts(int nutrition, double saturation, boolean alwaysEdible, int burnTicks, String rarity,
            int compostChance) {
    }

    private volatile @Nullable Facts facts;

    private Facts facts() {
        Facts known = facts;
        if (known != null) {
            return known;
        }
        dev.magnetite.bridge.HostCall.Result r = dev.magnetite.bridge.HostCall.call(dev.magnetite.bridge.HostCall.ITEM,
                0, new dev.magnetite.bridge.Wire.Writer().i32(0).text(key.toString()).toBytes());
        if (!r.ok()) {
            return new Facts(-1, 0, false, 0, "common", -1);
        }
        dev.magnetite.bridge.Wire.Reader in = r.reader();
        known = new Facts(in.i32(), Double.longBitsToDouble(in.i64()), in.i32() != 0, in.i32(), in.text(), in.i32());
        facts = known;
        return known;
    }

    @Override
    public boolean isEdible() {
        // Like CraftItemType, an item with the food component is edible.
        return facts().nutrition() >= 0;
    }

    @Override
    public boolean isFuel() {
        return facts().burnTicks() > 0;
    }

    @Override
    public int getBurnDuration() {
        return facts().burnTicks();
    }

    @Override
    public org.bukkit.inventory.ItemRarity getItemRarity() {
        return org.bukkit.inventory.ItemRarity.valueOf(facts().rarity().toUpperCase(java.util.Locale.ROOT));
    }

    @Override
    public boolean isCompostable() {
        return facts().compostChance() >= 0;
    }

    @Override
    public float getCompostChance() {
        int chance = facts().compostChance();
        if (chance < 0) {
            throw new IllegalArgumentException(key + " is not compostable");
        }
        return chance / 100.0F;
    }

    @Override
    public org.bukkit.inventory.@Nullable CreativeCategory getCreativeCategory() {
        // Like CraftItemType, creative tabs are no longer a property of items.
        return org.bukkit.inventory.CreativeCategory.BUILDING_BLOCKS;
    }

    @Override
    public boolean isRecord() {
        return key.getKey().startsWith("music_disc_");
    }

    @Override
    public boolean isEnabledByFeature(World world) {
        return true;
    }

    @Override
    public @Nullable ItemType getCraftingRemainingItem() {
        return null;
    }

    @Override
    public Multimap<Attribute, AttributeModifier> getDefaultAttributeModifiers() {
        return defaultModifiers(null);
    }

    @Override
    public Multimap<Attribute, AttributeModifier> getDefaultAttributeModifiers(EquipmentSlot slot) {
        return defaultModifiers(slot);
    }

    // The default attribute modifiers component, for one slot or for all of them.
    private Multimap<Attribute, AttributeModifier> defaultModifiers(@Nullable EquipmentSlot slot) {
        io.papermc.paper.datacomponent.item.ItemAttributeModifiers modifiers = dev.magnetite.bridge.inventory.ItemDefaults
                .get(this, io.papermc.paper.datacomponent.DataComponentTypes.ATTRIBUTE_MODIFIERS);
        if (modifiers == null) {
            return ImmutableMultimap.of();
        }
        ImmutableMultimap.Builder<Attribute, AttributeModifier> out = ImmutableMultimap.builder();
        for (io.papermc.paper.datacomponent.item.ItemAttributeModifiers.Entry e : modifiers.modifiers()) {
            if (slot == null || e.getGroup().test(slot)) {
                out.put(e.attribute(), e.modifier());
            }
        }
        return out.build();
    }

    @Override
    public <T> @Nullable T getDefaultData(io.papermc.paper.datacomponent.DataComponentType.Valued<T> type) {
        return dev.magnetite.bridge.inventory.ItemDefaults.get(this, type);
    }

    @Override
    public boolean hasDefaultData(io.papermc.paper.datacomponent.DataComponentType type) {
        return dev.magnetite.bridge.inventory.ItemDefaults.has(this, type);
    }

    @Override
    public Set<io.papermc.paper.datacomponent.DataComponentType> getDefaultDataTypes() {
        return dev.magnetite.bridge.inventory.ItemDefaults.types(this);
    }

    @Override
    public boolean equals(Object obj) {
        return obj == this;
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    @Override
    public String toString() {
        return "ItemType[" + key + "]";
    }
}
